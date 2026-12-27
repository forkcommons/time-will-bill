//! The doors, rules and rendering of the design area, through the real API.

use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_design::templates;

async fn app() -> TestApp {
    TestApp::new(vec![twb_settings::area(), twb_design::area()]).await
}

fn multipart(field: &str, filename: &str, content_type: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbdesign";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn design_json(page_size: &str) -> Value {
    twb_design::default::default_template(page_size)
}

async fn add_bill(app: &TestApp) -> i64 {
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, email, address, vat_id, country, created_at, updated_at)
             VALUES ('Example Client', 'client@example.test', '1 Example Street', 'GB123456789', 'GB', ?1, ?1)",
            [now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, client_address,
                 issue_date, due_date, status, subtotal, tax_rate, tax_amount, total_amount, currency_code,
                 notes, terms, payment_details_text, created_by, created_at, updated_at)
             VALUES ('INV-1001', ?1, 'Example Client', 'client@example.test', '1 Example Street',
                 '2026-03-01', '2026-03-31', 'draft', 2200000, 200000, 440000, 2640000, 'EUR',
                 'Thank you', 'Payment within 30 days', 'IBAN: GB29 NWBK 6016 1331 9268 19\nBIC: NWBKGB2L', 1, ?2, ?2)",
            params![client_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, position, created_at)
             VALUES (?1, 'Design work', 100000, 1000000, 1000000, 'time', 0, ?2)",
            params![invoice_id, now],
        )?;
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, position, created_at)
             VALUES (?1, 'Hosting', 10000, 1200000, 1200000, 'manual', 1, ?2)",
            params![invoice_id, now],
        )?;
        Ok(invoice_id)
    })
    .await
}

#[tokio::test]
async fn the_default_design_is_made_for_each_page_size_and_saved() {
    let app = app().await;
    let (admin, ann) = (app.admin().await, app.member().await);
    assert_eq!(
        ann.get("/api/v1/invoice-pdf-templates/A4").await.status,
        403
    );

    let reply = admin.get("/api/v1/invoice-pdf-templates/A4").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let template = &reply.json["template"];
    assert_eq!(template["page_size"], "A4");
    assert_eq!(template["date_format"], "%d.%m.%Y");
    let parsed: Value = serde_json::from_str(template["template_json"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["page"]["size"], "A4");
    assert_eq!(parsed["elements"].as_array().unwrap().len(), 20);

    let list = admin.get("/api/v1/invoice-pdf-templates").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["templates"].as_array().unwrap().len(), 1);

    let bad = admin.get("/api/v1/invoice-pdf-templates/Bogus").await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["page_size"].is_string());

    let mut design = design_json("A4");
    design["elements"].as_array_mut().unwrap().push(json!({
        "type": "text", "x": 10, "y": 10, "text": "Hello {{ invoice.client_name }}",
        "width": 200, "style": {"font": "Helvetica", "size": 12, "color": "#123456"}
    }));
    let saved = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": design, "date_format": "%Y-%m-%d"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["template"]["date_format"], "%Y-%m-%d");
    let stored: Value =
        serde_json::from_str(saved.json["template"]["template_json"].as_str().unwrap()).unwrap();
    assert_eq!(stored["page"]["width"], 210.0);
    assert_eq!(stored["page"]["height"], 297.0);
    assert_eq!(stored["elements"].as_array().unwrap().len(), 21);
    let id = saved.json["template"]["id"].as_i64().unwrap();
    let admin_id = admin.user_id;
    let changed: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'invoice_pdf_template' AND entity_id = ?1 AND user_id = ?2",
                params![id, admin_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(changed >= 1, "{changed}");

    let bad = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": "{not json"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["template_json"].is_string());
    let bad = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": {"page": {"size": "A4"}, "elements": [{"type": "spaceship"}]}}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    let bad = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": design, "date_format": "this is much too long to be a format string at all, really"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["date_format"].is_string());

    let letter = admin.get("/api/v1/invoice-pdf-templates/Letter").await;
    assert_eq!(letter.status, 200, "{}", letter.json);
    assert_eq!(letter.json["template"]["page_size"], "Letter");

    let reset = admin
        .post("/api/v1/invoice-pdf-templates/A4/reset", json!({}))
        .await;
    assert_eq!(reset.status, 200, "{}", reset.json);
    let parsed: Value =
        serde_json::from_str(reset.json["template"]["template_json"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["elements"].as_array().unwrap().len(), 20);

    let key = app.api_key(&admin, &["admin:all"]).await;
    assert_eq!(key.get("/api/v1/invoice-pdf-templates").await.status, 200);
    assert_eq!(
        key.get("/api/v1/invoice-pdf-templates/A4").await.status,
        200
    );
}

#[tokio::test]
async fn a_design_imports_exports_and_previews_as_a_pdf() {
    let app = app().await;
    let admin = app.admin().await;
    let _ = admin.get("/api/v1/invoice-pdf-templates/A4").await;

    let exported = admin.get("/api/v1/invoice-pdf-templates/A4/export").await;
    assert_eq!(exported.status, 200);
    assert!(
        exported
            .headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("invoice_pdf_template_A4.json")
    );
    assert!(exported.text().trim_start().starts_with('{'));

    let letter = design_json("Letter").to_string();
    let (kind, body) = multipart(
        "json_file",
        "layout.json",
        "application/json",
        letter.as_bytes(),
    );
    let imported = admin
        .send(
            Method::POST,
            "/api/v1/invoice-pdf-templates/A4/import",
            &kind,
            body,
        )
        .await;
    assert_eq!(imported.status, 200, "{}", imported.text());
    assert_eq!(imported.json["template"]["page_size"], "Letter");
    let stored: Value =
        serde_json::from_str(imported.json["template"]["template_json"].as_str().unwrap()).unwrap();
    assert_eq!(stored["page"]["width"], 216.0);
    assert_eq!(stored["page"]["height"], 279.0);

    let (kind, body) = multipart("json_file", "bad.json", "application/json", b"not json");
    let bad = admin
        .send(
            Method::POST,
            "/api/v1/invoice-pdf-templates/A4/import",
            &kind,
            body,
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());

    let (kind, body) = multipart(
        "json_file",
        "bad.json",
        "application/json",
        b"{\"elements\":[]}",
    );
    let bad = admin
        .send(
            Method::POST,
            "/api/v1/invoice-pdf-templates/A4/import",
            &kind,
            body,
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());

    let preview = admin
        .post(
            "/api/v1/invoice-pdf-templates/A4/preview",
            json!({"template_json": design_json("A4")}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.text());
    assert_eq!(&preview.body[..5], b"%PDF-");

    let bad = admin
        .post(
            "/api/v1/invoice-pdf-templates/A4/preview",
            json!({"template_json": {"page": {"size": "A4"}, "elements": [{"type": "text"}]}}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["template_json"].is_string());

    let missing = admin
        .post(
            "/api/v1/invoice-pdf-templates/A4/preview",
            json!({"template_json": design_json("A4"), "invoice_id": 999}),
        )
        .await;
    assert_eq!(missing.status, 404, "{}", missing.json);

    let default = admin.get("/api/v1/invoice-pdf-templates/A4/default").await;
    assert_eq!(default.status, 200, "{}", default.json);
    assert_eq!(default.json["page"]["size"], "A4");
}

#[tokio::test]
async fn a_look_shows_on_the_preview_and_its_settings_are_saved() {
    let app = app().await;
    let (admin, ann) = (app.admin().await, app.member().await);
    let page = "/api/v1/settings/bill_design";
    let got = admin.get(page).await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert_eq!(got.json["invoice_look_preset"], "modern");
    assert_eq!(got.json["invoice_look_accent"], "");
    assert_eq!(got.json["invoice_pdf_template"], "visual");
    assert_eq!(ann.get(page).await.status, 403);
    assert_eq!(
        ann.put(page, json!({"invoice_look_preset": "warm"}))
            .await
            .status,
        403
    );
    let saved = admin
        .put(
            page,
            json!({
                "invoice_look_preset": "warm",
                "invoice_look_accent": "#A84A24",
                "invoice_look_font": "serif",
                "invoice_notes": "Pay soon",
                "invoice_terms": "Two weeks",
                "pdf_credit_line": true,
                "invoice_pdf_template": "builtin:simple"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["invoice_look_preset"], "warm");
    assert_eq!(saved.json["pdf_credit_line"], true);
    let bad = admin
        .put(page, json!({"invoice_look_preset": "purple"}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["invoice_look_preset"].is_string());
    let preview = admin
        .post(
            "/api/v1/bill-design/preview",
            json!({"preset": "minimal", "accent": "#123456", "font": "sans"}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.text());
    assert_eq!(&preview.body[..5], b"%PDF-");
    assert_eq!(
        ann.post("/api/v1/bill-design/preview", json!({}))
            .await
            .status,
        403
    );
    let missing = admin
        .post("/api/v1/bill-design/preview", json!({"invoice_id": 999}))
        .await;
    assert_eq!(missing.status, 404, "{}", missing.json);
}

#[tokio::test]
async fn saved_templates_are_managed_copied_uploaded_and_deleted() {
    let app = app().await;
    let (admin, ann) = (app.admin().await, app.member().await);
    let base = "/api/v1/invoice-look-templates";
    assert_eq!(ann.get(base).await.status, 403);
    assert_eq!(
        ann.post(base, json!({"name": "X", "look": {"preset": "warm"}}))
            .await
            .status,
        403
    );

    let bad = admin
        .post(base, json!({"name": "", "look": {"preset": "warm"}}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["name"].is_string());
    let bad = admin
        .post(base, json!({"name": "X", "look": {"preset": "purple"}}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["look"].is_string());

    let created = admin
        .post(
            base,
            json!({"name": "First", "description": "  warm look  ", "look": {"preset": "classic", "accent": "#112233", "font": "serif"}}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let tpl = &created.json["template"];
    assert_eq!(tpl["name"], "First");
    assert_eq!(tpl["description"], "warm look");
    assert_eq!(tpl["look"]["preset"], "classic");
    assert_eq!(tpl["reference"], "html:1");
    assert_eq!(tpl["version_number"], 1);
    let id = tpl["id"].as_i64().unwrap();

    let twice = admin
        .post(base, json!({"name": "First", "look": {"preset": "warm"}}))
        .await;
    assert_eq!(twice.status, 400, "{}", twice.json);
    assert!(twice.json["fields"]["name"].is_string());

    let updated = admin
        .put(
            &format!("{base}/{id}"),
            json!({"name": "First", "description": "second", "look": {"preset": "warm", "accent": "#A84A24", "font": "sans"}}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["template"]["look"]["preset"], "warm");
    assert_eq!(updated.json["template"]["description"], "second");

    let dup = admin
        .post(&format!("{base}/{id}/duplicate"), json!({}))
        .await;
    assert_eq!(dup.status, 201, "{}", dup.json);
    assert_eq!(dup.json["template"]["name"], "First copy");
    assert_eq!(dup.json["template"]["source"], "duplicated");

    // Upload of an HTML file keeps the source.
    let (kind, body) = multipart(
        "file",
        "My Layout.html",
        "text/html",
        b"<html><body>Hi</body></html>",
    );
    let uploaded = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(uploaded.status, 201, "{}", uploaded.text());
    assert_eq!(uploaded.json["template"]["name"], "My Layout");
    assert_eq!(uploaded.json["template"]["source"], "uploaded");
    let uploaded_id = uploaded.json["template"]["id"].as_i64().unwrap();
    assert_eq!(
        admin
            .get(&format!("{base}/{uploaded_id}/download"))
            .await
            .text(),
        "<html><body>Hi</body></html>"
    );
    let (kind, body) = multipart("file", "notes.txt", "text/plain", b"hello");
    let bad = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());
    let (kind, body) = multipart("file", "empty.html", "text/html", b"");
    let bad = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());
    let big = vec![b'a'; 512 * 1024 + 1];
    let (kind, body) = multipart("file", "big.html", "text/html", &big);
    let bad = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());

    // Used by: the default setting and a legal entity.
    let reference = format!("html:{id}");
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO billing_entities (short_name, legal_name, pdf_template, created_at, updated_at)
             VALUES ('Acme', 'ACME LTD', ?1, ?2, ?2)",
            params![&reference, now],
        )?;
        tx.set_setting("invoice_pdf_template", &reference)
    })
    .await;
    let listed = admin.get(base).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(listed.json["total"], 3);
    let first = listed.json["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .unwrap();
    let used: Vec<&str> = first["used_by"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(used.contains(&"Default"), "{used:?}");
    assert!(used.contains(&"Acme"), "{used:?}");

    let download = admin.get(&format!("{base}/{id}/download")).await;
    assert_eq!(download.status, 200);
    assert!(download.text().contains("classic") || download.text().contains("warm"));

    // Delete clears the default and hides the row.
    assert_eq!(admin.delete(&format!("{base}/{id}")).await.status, 204);
    assert_eq!(admin.get(&format!("{base}/{id}")).await.status, 404);
    assert_eq!(
        admin.get("/api/v1/settings/bill_design").await.json["invoice_pdf_template"],
        "visual"
    );
    assert_eq!(admin.delete(&format!("{base}/{id}")).await.status, 404);
    assert_eq!(
        admin.delete(&format!("{base}/{uploaded_id}")).await.status,
        204
    );
    assert!(dup.json["template"]["id"].as_i64().unwrap() > 0);
}

#[tokio::test]
async fn templates_resolve_frozen_entity_and_office_choice() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice_id = add_bill(&app).await;

    // Default: visual.
    let resolved = app
        .read(move |r| templates::resolve_invoice_template(r, invoice_id))
        .await;
    assert_eq!(resolved.reference, "visual");
    assert!(resolved.is_visual());
    assert_eq!(resolved.name, "Visual layout");

    // Office choice builtin:simple.
    app.write(|tx| tx.set_setting("invoice_pdf_template", "builtin:simple"))
        .await;
    let resolved = app
        .read(move |r| templates::resolve_invoice_template(r, invoice_id))
        .await;
    assert_eq!(resolved.reference, "builtin:simple");
    assert_eq!(resolved.name, "simple (built-in)");
    assert!(resolved.html.is_some());
    assert!(
        app.read(|r| templates::ref_exists(r, Some("builtin:simple")))
            .await
    );
    assert!(
        !app.read(|r| templates::ref_exists(r, Some("builtin:nope")))
            .await
    );
    assert_eq!(
        app.read(|r| templates::ref_label(r, Some("builtin:nope")))
            .await,
        "Visual layout"
    );
    let choices = app.read(templates::template_choices).await;
    assert_eq!(
        choices.last().map(|(r, l)| (r.as_str(), l.as_str())),
        Some(("visual", "Visual layout"))
    );
    assert!(
        choices
            .iter()
            .any(|(r, l)| r == "builtin:simple" && l == "simple (built-in)")
    );

    // A saved template picked on the legal entity.
    let created = admin
        .post(
            "/api/v1/invoice-look-templates",
            json!({"name": "Classic look", "look": {"preset": "classic", "accent": "#112233", "font": "serif"}}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template_id = created.json["template"]["id"].as_i64().unwrap();
    let entity_id = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO billing_entities (short_name, legal_name, pdf_template, created_at, updated_at)
                 VALUES ('Acme', 'ACME LTD', ?1, ?2, ?2)",
                params![format!("html:{template_id}"), now],
            )?;
            tx.execute(
                "UPDATE invoices SET billing_entity_id = ?1 WHERE id = ?2",
                params![tx.last_insert_rowid(), invoice_id],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let resolved = app
        .read(move |r| templates::resolve_invoice_template(r, invoice_id))
        .await;
    assert_eq!(resolved.reference, format!("html:{template_id}"));
    assert_eq!(resolved.name, "Classic look");
    assert_eq!(
        resolved.look.as_ref().and_then(|l| l.preset.as_deref()),
        Some("classic")
    );
    let used = app.read(templates::used_by).await;
    assert!(used.contains_key(&format!("html:{template_id}")));
    assert!(
        used.get("builtin:simple")
            .is_some_and(|who| who.contains(&"Default".to_owned()))
    );
    let entities = app.read(templates::entities_with_own_template).await;
    assert!(entities.iter().any(|(_, name, _)| name == "Acme"));
    let _ = entity_id;

    // Leaving draft fixes the reference and version on the bill.
    let frozen = app
        .read(move |r| templates::freeze_value(r, invoice_id))
        .await
        .expect("a value to freeze");
    assert_eq!(frozen.0, format!("html:{template_id}"));
    assert!(frozen.1.is_some());
    let (reference, version_id) = frozen;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET pdf_template_ref = ?1, pdf_template_version_id = ?2 WHERE id = ?3",
            params![reference, version_id, invoice_id],
        )?;
        Ok(())
    })
    .await;
    // A second call does nothing: it is frozen already.
    assert_eq!(
        app.read(move |r| templates::freeze_value(r, invoice_id))
            .await,
        None
    );
    // Changing the template later does not change the frozen bill.
    let updated = admin
        .put(
            &format!("/api/v1/invoice-look-templates/{template_id}"),
            json!({"name": "Classic look", "html": "<p>new body</p>"}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["template"]["version_number"], 2);
    let frozen_now = app
        .read(move |r| templates::resolve_invoice_template(r, invoice_id))
        .await;
    assert_eq!(frozen_now.reference, format!("html:{template_id}"));
    assert_eq!(frozen_now.html.as_deref(), Some(""));

    // A bill that left draft without a frozen reference prints as visual.
    let sent_id = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_id, client_name, issue_date, due_date, status, created_by, created_at, updated_at)
                 VALUES ('INV-1002', 1, 'Example Client', '2026-03-01', '2026-03-31', 'sent', 1, ?1, ?1)",
                [now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let resolved = app
        .read(move |r| templates::resolve_invoice_template(r, sent_id))
        .await;
    assert!(resolved.is_visual());
    assert!(
        app.read(move |r| templates::uses_visual_layout(r, sent_id))
            .await
    );

    // parse_ref and labels.
    assert_eq!(
        templates::parse_ref(Some("builtin:simple")),
        ("builtin", Some("simple".to_owned()))
    );
    assert_eq!(
        templates::parse_ref(Some("html:7")),
        ("html", Some("7".to_owned()))
    );
    assert_eq!(templates::parse_ref(Some("visual")), ("visual", None));
    assert_eq!(
        app.read(|r| templates::ref_label(r, Some("builtin:simple")))
            .await,
        "simple (built-in)"
    );
}

#[tokio::test]
async fn a_bill_prints_with_the_visual_design_and_with_a_look() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice_id = add_bill(&app).await;

    let visual = twb_design::render::render_invoice(&app.app, invoice_id, "A4", false)
        .await
        .expect("visual pdf");
    assert_eq!(&visual.bytes[..5], b"%PDF-");
    assert_eq!(visual.reference, "visual");
    assert_eq!(visual.number, "INV-1001");
    assert_eq!(visual.page_size, "A4");

    // Another page size prints that size.
    let letter = twb_design::render::render_invoice(&app.app, invoice_id, "Letter", false)
        .await
        .expect("letter pdf");
    assert_eq!(&letter.bytes[..5], b"%PDF-");
    assert_eq!(letter.page_size, "Letter");

    // A built-in look with the office look settings.
    app.write(|tx| tx.set_setting("invoice_pdf_template", "builtin:simple"))
        .await;
    app.write(|tx| {
        tx.set_setting("invoice_look_preset", "warm")?;
        tx.set_setting("invoice_look_accent", "#A84A24")?;
        tx.set_setting("invoice_look_font", "serif")?;
        tx.set_setting("pdf_credit_line", "true")
    })
    .await;
    let looked = twb_design::render::render_invoice(&app.app, invoice_id, "A4", false)
        .await
        .expect("look pdf");
    assert_eq!(&looked.bytes[..5], b"%PDF-");
    assert_eq!(looked.reference, "builtin:simple");

    // A saved template with its own look.
    let created = admin
        .post(
            "/api/v1/invoice-look-templates",
            json!({"name": "Blue", "look": {"preset": "modern", "accent": "#0055aa", "font": "sans"}}),
        )
        .await;
    let template_id = created.json["template"]["id"].as_i64().unwrap();
    let reference = format!("html:{template_id}");
    let ref_for_write = reference.clone();
    app.write(move |tx| tx.set_setting("invoice_pdf_template", &ref_for_write))
        .await;
    let saved = twb_design::render::render_invoice(&app.app, invoice_id, "A4", false)
        .await
        .expect("saved template pdf");
    assert_eq!(&saved.bytes[..5], b"%PDF-");
    assert_eq!(saved.reference, reference);

    // The saved design is used when the bill prints with the visual layout.
    app.write(|tx| tx.set_setting("invoice_pdf_template", "visual"))
        .await;
    let custom = json!({
        "page": {"size": "A4", "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20}},
        "elements": [{"type": "text", "x": 40, "y": 40, "text": "Custom {{ invoice.display_number }}", "width": 300,
                      "style": {"font": "Helvetica-Bold", "size": 20, "color": "#123456", "align": "left"}}]
    });
    let saved_design = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": custom}),
        )
        .await;
    assert_eq!(saved_design.status, 200, "{}", saved_design.json);
    let custom_pdf = twb_design::render::render_invoice(&app.app, invoice_id, "A4", false)
        .await
        .expect("custom design pdf");
    assert_eq!(&custom_pdf.bytes[..5], b"%PDF-");

    // With no invoices at all, both previews use the sample bill.
    let empty = TestApp::new(vec![twb_settings::area(), twb_design::area()]).await;
    let admin = empty.admin().await;
    let preview_look = admin
        .post("/api/v1/bill-design/preview", json!({"preset": "classic"}))
        .await;
    assert_eq!(preview_look.status, 200, "{}", preview_look.text());
    assert_eq!(&preview_look.body[..5], b"%PDF-");
    let preview_design = admin
        .post(
            "/api/v1/invoice-pdf-templates/A4/preview",
            json!({"template_json": design_json("A4")}),
        )
        .await;
    assert_eq!(preview_design.status, 200, "{}", preview_design.text());
    assert_eq!(&preview_design.body[..5], b"%PDF-");
}

#[tokio::test]
async fn the_default_design_follows_the_old_schema() {
    for size in twb_design::store::PAGE_SIZES {
        let value = twb_design::default::default_template(size);
        assert_eq!(value["page"]["size"], size);
        assert_eq!(value["page"]["margin"]["top"], 20);
        let elements = value["elements"].as_array().unwrap();
        assert_eq!(elements.len(), 20);
        let (w, h) = twb_design::store::page_dimensions_mm(size);
        if size == "A4" {
            assert_eq!((w, h), (210.0, 297.0));
            let (pw, ph) = twb_design::store::page_dimensions_points(size);
            assert!((pw - 595.2755905511812).abs() < 0.001);
            assert!((ph - 841.8897637795277).abs() < 0.001);
        }
        twb_design::default::validate_template_json(&value).unwrap();
        let text = twb_design::default::normalize_template_json(size, &value.to_string()).unwrap();
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["page"]["width"], w);
        assert_eq!(back["page"]["height"], h);
    }
    assert!(
        !twb_design::default::validate_template_json(
            &json!({"page": {"size": "Z9"}, "elements": []})
        )
        .is_ok()
    );
    assert!(
        !twb_design::default::validate_template_json(
            &json!({"page": {"size": "A4"}, "elements": [{"type": "image"}]})
        )
        .is_ok()
    );
    assert!(
        !twb_design::default::validate_template_json(
            &json!({"page": {"size": "A4"}, "elements": [{"type": "table", "x": 0, "y": 0}]})
        )
        .is_ok()
    );
}

async fn add_rich_bill(app: &TestApp) -> i64 {
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, email, address, vat_id, codice_fiscale, country, phone, contact_person, custom_fields, created_at, updated_at)
             VALUES ('Example Client', 'client@example.test', '1 Example Street', 'DE123', NULL, 'DE', '+49 30 555 0100', 'Ms Buyer',
                     '{\"bank_details\":\"Client Bank\\nIBAN DE00\"}', ?1, ?1)",
            [now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, code, description, billing_ref, client_id, created_at, updated_at)
             VALUES ('Web', 'WEB', 'Site', 'PO-1', ?1, ?2, ?2)",
            params![client_id, now],
        )?;
        let project_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoices (invoice_number, project_id, client_id, client_name, client_email, client_address,
                 issue_date, due_date, status, subtotal, tax_rate, tax_amount, tax2_rate, tax2_compound, tax2_amount,
                 total_amount, amount_paid, payment_status, payment_date, payment_method, payment_reference, payment_notes,
                 currency_code, notes, terms, payment_details_text, created_by, created_at, updated_at)
             VALUES ('INV-2001', ?1, ?2, 'Example Client', 'client@example.test', '1 Example Street',
                 '2026-03-01', '2026-03-31', 'draft', 2000000, 200000, 400000, 50000, 1, 100000,
                 2500000, 500000, 'partially_paid', '2026-03-02', 'Card', 'REF-9', 'Part paid',
                 'EUR', 'Work done', 'Payment within 30 days', 'Pay to account X', 1, ?3, ?3)",
            params![project_id, client_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, tax_rate, tax2_applies, kind, position, created_at)
             VALUES (?1, 'Design work', 10000, 1000000, 1000000, 200000, 1, 'time', 0, ?2)",
            params![invoice_id, now],
        )?;
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, tax_rate, tax2_applies, kind, position, created_at)
             VALUES (?1, 'Hosting', 20000, 500000, 1000000, 200000, 1, 'manual', 1, ?2)",
            params![invoice_id, now],
        )?;
        Ok(invoice_id)
    })
    .await
}

const ALL_NAMES: &str = r#"<html><body>
{{ buyer.tax_id }}|{{ buyer.vat_number }}|{{ buyer.registration_number }}|{{ buyer.name }}|{{ buyer.country }}|{{ buyer.address }}|{{ buyer.email }}|{{ buyer.bank_info }}
|{{ seller.tax_id }}|{{ seller.vat_number }}|{{ seller.registration_number }}|{{ seller.name }}|{{ seller.country }}|{{ seller.address }}|{{ seller.email }}|{{ seller.phone }}|{{ seller.website }}|{{ seller.logo }}
|{{ format_tax_rate(tax_rate) }}|{{ has_second_tax }}|{{ tax_amount }}|{{ tax2_amount }}|{{ tax2_rate }}|{{ tax_lines|length }}|{{ tax_rows|length }}
|{{ money(subtotal) }}|{{ money(discount) }}|{{ money(total) }}|{{ currency }}|{{ tax_word }}|{{ page_size }}|{{ show_hours }}|{{ show_breakdown }}
|{{ payment_purpose }}|{{ terms }}|{{ payment_details }}|{{ doc_date(invoice.issue_date) }}|{{ doc_date(invoice.due_date, '%d.%m.%Y') }}|{{ qty(rows[0].quantity) }}|{{ money(rows[0].total) }}|{{ lines('a
b') }}|{{ paragraphs('x

y') }}
|{{ invoice.payment_date }}|{{ invoice.payment_method }}|{{ invoice.payment_status }}|{{ invoice.payment_reference }}|{{ invoice.payment_notes }}|{{ invoice.amount_paid }}|{{ invoice.outstanding_amount }}|{{ doc_date(invoice.payment_date) }}|{{ doc_date(now) }}|{{ invoice.client.contact_person }}|{{ invoice.client.phone }}|{{ invoice.project.name }}|{{ invoice.created_at }}|{{ invoice.updated_at }}
</body></html>"#;

#[tokio::test]
async fn html_templates_print_the_old_names_filters_and_helpers() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.set_setting("company_name", "Northwind LLC")?;
        tx.set_setting("company_tax_id", "400")?;
        tx.set_setting("company_address", "2 Example Road")?;
        tx.set_setting("company_country", "GB")?;
        tx.set_setting("company_email", "billing@seller.example")?;
        tx.set_setting("company_phone", "+44 20 555 0100")?;
        tx.set_setting("company_website", "seller.example")?;
        tx.set_setting("currency", "EUR")
    })
    .await;
    let invoice_id = add_rich_bill(&app).await;

    let created = admin
        .post(
            "/api/v1/invoice-look-templates",
            json!({"name": "All names", "html": ALL_NAMES, "description": "Old names"}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template_id = created.json["template"]["id"].as_i64().unwrap();
    assert_eq!(created.json["template"]["version_number"], 1);

    let preview = admin
        .post(
            "/api/v1/invoice-look-templates/preview-html",
            json!({"html": ALL_NAMES, "invoice_id": invoice_id}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    let html = preview.json["html"].as_str().unwrap();
    assert!(
        html.contains(
            "DE123|DE123||Example Client|DE|1 Example Street|client@example.test|Client Bank"
        ),
        "{html}"
    );
    assert!(html.contains("|400|400|400|Northwind LLC|GB|2 Example Road|billing@seller.example|+44 20 555 0100|seller.example|"), "{html}");
    assert!(html.contains("|20|True|50.0|12.0|5.0|2|2"), "{html}");
    assert!(
        html.contains("|200.00|0.00|250.00|EUR|VAT|A4|True|True"),
        "{html}"
    );
    assert!(html.contains("|Work done|Payment within 30 days|Pay to account X|01/03/2026|31.03.2026|1|100.00|a<br>b|<p>x</p><p>y</p>"), "{html}");
    assert!(html.contains("|2026-03-02|Card|partially_paid|REF-9|Part paid|50.0|200.0|02/03/2026|04/03/2026|Ms Buyer|+49 30 555 0100|Web|2026-03-04|2026-03-04"), "{html}");

    // The PDF prints from the template.
    app.write(move |tx| tx.set_setting("invoice_pdf_template", &format!("html:{template_id}")))
        .await;
    let printed = twb_design::render::render_invoice(&app.app, invoice_id, "A4", false)
        .await
        .expect("html pdf");
    assert_eq!(&printed.bytes[..5], b"%PDF-");
    assert_eq!(printed.reference, format!("html:{template_id}"));

    // The free-placement designer sees the payment fields, contact person, phone, project and dates.
    let design = twb_pdf::Design::from_json(
        &json!({
            "page": {"size": "A4", "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20}},
            "elements": [{
                "type": "text", "x": 20, "y": 20, "width": 500,
                "text": "{{ invoice.payment_date }}|{{ invoice.payment_method }}|{{ invoice.payment_status }}|{{ invoice.payment_reference }}|{{ invoice.payment_notes }}|{{ invoice.amount_paid }}|{{ invoice.outstanding_amount }}|{{ invoice.client.contact_person }}|{{ invoice.client.phone }}|{{ invoice.project.name }}|{{ invoice.created_at }}|{{ format_date(now) }}",
                "style": {"font": "Helvetica", "size": 10, "color": "#000000"}
            }]
        })
        .to_string(),
    )
    .unwrap();
    let doc = app
        .read(move |r| {
            let format = twb_design::doc::date_pattern(r, None)?;
            Ok(twb_design::doc::collect(r, invoice_id, &format, false)?.doc)
        })
        .await;
    let data = twb_pdf::test_support::design_data_for_test(&design, &doc).unwrap();
    let lines: Vec<String> = data["elements"][0]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap_or("").to_owned())
        .collect();
    let text = lines.join("\n").replace('\u{200b}', "");
    assert_eq!(
        text,
        "2026-03-02|Card|partially_paid|REF-9|Part paid|50.00|200.00|Ms Buyer|+49 30 555 0100|Web|2026-03-04|2026-03-04",
        "{text}"
    );
}

fn multipart_upload(field: &str, filename: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    multipart(field, filename, "text/html", bytes)
}

#[tokio::test]
async fn saved_builtin_copied_uploaded_and_checked_templates() {
    let app = app().await;
    let admin = app.admin().await;
    let base = "/api/v1/invoice-look-templates";

    // Copy a built-in template.
    let copied = admin
        .post(&format!("{base}/builtin/simple/duplicate"), json!({}))
        .await;
    assert_eq!(copied.status, 201, "{}", copied.json);
    assert_eq!(copied.json["template"]["name"], "simple copy");
    assert_eq!(copied.json["template"]["source"], "duplicated");
    assert_eq!(
        copied.json["template"]["html"].as_str().unwrap(),
        twb_pdf::builtin_html("simple").unwrap()
    );
    let copied_id = copied.json["template"]["id"].as_i64().unwrap();
    let builtin = admin.get(&format!("{base}/builtin/simple")).await;
    assert_eq!(builtin.status, 200, "{}", builtin.json);
    assert_eq!(builtin.json["name"], "simple");
    let download = admin.get(&format!("{base}/builtin/simple/download")).await;
    assert_eq!(download.status, 200);
    assert!(download.text().contains("Built-in invoice template"));
    assert_eq!(admin.get(&format!("{base}/builtin/nope")).await.status, 404);

    // Upload: valid file, then the same name again gets a number.
    let (kind, body) = multipart_upload(
        "file",
        "My Layout.html",
        b"<html><body>Hi {{ buyer.name }}</body></html>",
    );
    let uploaded = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(uploaded.status, 201, "{}", uploaded.text());
    assert_eq!(uploaded.json["template"]["name"], "My Layout");
    let (kind, body) = multipart_upload(
        "file",
        "My Layout.html",
        b"<html><body>Hi again</body></html>",
    );
    let uploaded2 = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(uploaded2.status, 201, "{}", uploaded2.text());
    assert_eq!(uploaded2.json["template"]["name"], "My Layout (2)");

    // A broken template is refused with its line and hint.
    let (kind, body) = multipart_upload(
        "file",
        "broken.html",
        b"<p>{{ buyer.name }}</p>\n<p>{{ buyer.vat }}</p>",
    );
    let bad = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());
    assert_eq!(bad.json["line"], 2);
    assert_eq!(bad.json["hint"], "buyer.tax_id");
    assert_eq!(admin.get(base).await.json["total"], 3);

    let (kind, body) = multipart_upload("file", "syntax.html", b"<p>\n{% if x %}");
    let bad = admin
        .send(Method::POST, &format!("{base}/upload"), &kind, body)
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());
    assert!(bad.json["line"].is_number());

    // Versions only grow when the HTML changes.
    let id = uploaded.json["template"]["id"].as_i64().unwrap();
    let same = admin
        .put(
            &format!("{base}/{id}"),
            json!({"name": "My Layout", "html": "<html><body>Hi {{ buyer.name }}</body></html>"}),
        )
        .await;
    assert_eq!(same.status, 200, "{}", same.json);
    assert_eq!(same.json["template"]["version_number"], 1);
    let changed = admin
        .put(
            &format!("{base}/{id}"),
            json!({"name": "My Layout", "html": "<html><body>Changed</body></html>"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["template"]["version_number"], 2);

    // Names: free_name numbers a taken name; deleted templates are hidden.
    let free = app
        .read(|r| twb_design::store::free_name(r, "My Layout"))
        .await;
    assert_eq!(free, "My Layout (3)");
    assert_eq!(
        admin.delete(&format!("{base}/{copied_id}")).await.status,
        204
    );
    assert_eq!(admin.get(&format!("{base}/{copied_id}")).await.status, 404);
    let listed = admin.get(base).await;
    assert_eq!(listed.json["total"], 2);

    // The editor preview endpoints.
    let preview = admin
        .post(
            &format!("{base}/preview-html"),
            json!({"html": "<p>{{ money(16666.66) }}</p>"}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert!(
        preview.json["html"]
            .as_str()
            .unwrap()
            .contains("<p>16\u{00a0}666.66</p>")
    );
    let pdf = admin
        .post(
            &format!("{base}/preview-pdf"),
            json!({"html": "<p>Preview</p>", "size": "A4"}),
        )
        .await;
    assert_eq!(pdf.status, 200, "{}", pdf.text());
    assert_eq!(&pdf.body[..5], b"%PDF-");
    let help = admin.get(&format!("{base}/html-help")).await;
    assert_eq!(help.status, 200, "{}", help.json);
    assert!(
        help.json["fonts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "LiberationSans-Regular.ttf")
    );
    assert!(
        help.json["variables"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["code"] == "buyer.bank_info")
    );
    let font = admin
        .get(&format!(
            "{base}/html-assets/fonts/LiberationSans-Regular.ttf"
        ))
        .await;
    assert_eq!(font.status, 200);
    assert_eq!(&font.body[..4], b"\x00\x01\x00\x00");

    // The code editor page is closed by default and opens on the Bill design page.
    let settings = admin.get("/api/v1/settings/bill_design").await;
    assert_eq!(settings.json["bill_design_code_editor"], false);
    let saved = admin
        .put(
            "/api/v1/settings/bill_design",
            json!({"bill_design_code_editor": true}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["bill_design_code_editor"], true);
}

async fn billing_app() -> TestApp {
    TestApp::new(vec![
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
        twb_design::area(),
    ])
    .await
}

async fn add_simple_draft(app: &TestApp, number: &str) -> i64 {
    let number = number.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT OR IGNORE INTO clients (id, name, email, created_at, updated_at)
             VALUES (1, 'Acme', 'pay@acme.test', ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, issue_date, due_date,
                 status, subtotal, tax_rate, tax_amount, total_amount, currency_code, created_by, created_at, updated_at)
             VALUES (?3, 1, 'Acme', 'pay@acme.test', '2026-03-01', '2026-03-31',
                 'draft', 1000000, 0, 0, 1000000, 'EUR', 1, ?1, ?1)",
            params![now, now, number],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, position, created_at)
             VALUES (?1, 'Work', 10000, 1000000, 1000000, 'manual', 0, ?2)",
            params![id, now],
        )?;
        Ok(id)
    })
    .await
}

#[tokio::test]
async fn a_bill_leaving_draft_freezes_its_design_and_prints_with_it() {
    let app = billing_app().await;
    assert!(app.app.registry().bill_print().is_some());
    let admin = app.admin().await;
    let source = "<html><body>FIRST {{ invoice.display_number }} {{ money(total) }}</body></html>";
    let created = admin
        .post(
            "/api/v1/invoice-look-templates",
            json!({"name": "Mine", "html": source}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template_id = created.json["template"]["id"].as_i64().unwrap();
    let reference = format!("html:{template_id}");
    let setting_ref = reference.clone();
    app.write(move |tx| tx.set_setting("invoice_pdf_template", &setting_ref))
        .await;
    let invoice_id = add_simple_draft(&app, "INV-3001").await;

    let sent = admin
        .post(
            &format!("/api/v1/invoices/{invoice_id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let (frozen_ref, version_id): (Option<String>, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT pdf_template_ref, pdf_template_version_id FROM invoices WHERE id = ?1",
                [invoice_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(frozen_ref.as_deref(), Some(reference.as_str()));
    let version_id = version_id.expect("version frozen");
    assert!(version_id > 0);

    // The bill's PDF goes through the design area with the frozen template.
    let pdf = admin
        .get(&format!("/api/v1/invoices/{invoice_id}/pdf"))
        .await;
    assert_eq!(pdf.status, 200, "{}", pdf.text());
    assert_eq!(&pdf.body[..5], b"%PDF-");
    let printed = twb_design::render::render_invoice(&app.app, invoice_id, "A4", false)
        .await
        .unwrap();
    assert_eq!(printed.reference, reference);

    // Changing the template later does not change the sent bill.
    let changed = admin
        .put(
            &format!("/api/v1/invoice-look-templates/{template_id}"),
            json!({"name": "Mine", "html": "<html><body>SECOND {{ invoice.display_number }}</body></html>"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let resolved = app
        .read(move |r| templates::resolve_invoice_template(r, invoice_id))
        .await;
    assert_eq!(resolved.version_id, Some(version_id));
    assert!(resolved.html.as_deref().unwrap().contains("FIRST"));

    // Paying a draft in full also freezes its design.
    let draft2 = add_simple_draft(&app, "INV-3002").await;
    app.write(move |tx| {
        twb_bills::status::settle(
            tx,
            draft2,
            Some(twb_core::Dec4::from_int(100).unwrap()),
            None,
        )
        .map(|_| ())
    })
    .await;
    let (frozen2, version2): (Option<String>, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT pdf_template_ref, pdf_template_version_id FROM invoices WHERE id = ?1",
                [draft2],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(frozen2.as_deref(), Some(reference.as_str()));
    assert!(version2.is_some());
}

#[tokio::test]
async fn an_old_sent_copy_prints_with_the_design_it_was_sent_with_not_a_newer_one() {
    let app = billing_app().await;
    let admin = app.admin().await;
    app.write(|tx| tx.set_setting("date_format", "YYYY-MM-DD"))
        .await;
    let first =
        "<html><body><p>FIRST {{ invoice.display_number }} {{ money(total) }}</p></body></html>";
    let second =
        "<html><body><p>SECOND {{ invoice.display_number }} {{ money(total) }}</p></body></html>";
    let created = admin
        .post(
            "/api/v1/invoice-look-templates",
            json!({"name": "One", "html": first}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template_id = created.json["template"]["id"].as_i64().unwrap();
    app.write(move |tx| tx.set_setting("invoice_pdf_template", &format!("html:{template_id}")))
        .await;

    let draft = add_simple_draft(&app, "INV-4001").await;
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{draft}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let copy = sent.json["invoice"]["sent_copies"][0]["id"]
        .as_i64()
        .unwrap();
    let stored: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT doc FROM invoice_sent_copies WHERE id = ?1",
                [copy],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(stored.contains("FIRST"), "the copy keeps what was sent");
    assert!(stored.contains("\"design\""), "the copy keeps its design");

    // A later template change does not change the old copy.
    let changed = admin
        .put(
            &format!("/api/v1/invoice-look-templates/{template_id}"),
            json!({"name": "One", "html": second}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let stored_again: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT doc FROM invoice_sent_copies WHERE id = ?1",
                [copy],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored_again, stored, "the old copy did not change");
    let pdf = admin
        .get(&format!("/api/v1/invoices/{draft}/sent-copies/{copy}"))
        .await;
    assert_eq!(pdf.status, 200, "{}", pdf.text());
    assert_eq!(&pdf.body[..5], b"%PDF-");

    // A bill sent before the fix holds only the bare doc (no design). It prints with the design
    // frozen on the bill, not with the built-in layout.
    let old_draft = add_simple_draft(&app, "INV-4002").await;
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{old_draft}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let doc = app
        .read(move |r| Ok(twb_bills::pdf::collect(r, old_draft, false)?.doc))
        .await;
    let plain = serde_json::to_string(&doc).unwrap();
    let old_copy = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO invoice_sent_copies (invoice_id, pdf, doc, number, total_amount, currency_code, how, created_by, created_at)
                 VALUES (?1, NULL, ?2, 'X', 1000000, 'EUR', 'sent', 1, ?3)",
                params![old_draft, plain, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let old_pdf = admin
        .get(&format!(
            "/api/v1/invoices/{old_draft}/sent-copies/{old_copy}"
        ))
        .await;
    assert_eq!(old_pdf.status, 200, "{}", old_pdf.text());
    assert_eq!(&old_pdf.body[..5], b"%PDF-");
    let html_pdf = twb_pdf::render_html_bill(&doc, first, "A4", "%d/%m/%Y", None).unwrap();
    let builtin_pdf = twb_pdf::render_bill(&doc, &twb_pdf::Look::default()).unwrap();
    assert_ne!(
        old_pdf.body, builtin_pdf,
        "an old copy is not the built-in layout"
    );
    assert_eq!(
        old_pdf.body, html_pdf,
        "an old copy prints with the design frozen on the bill"
    );

    // The visual design is frozen in the copy too.
    app.write(|tx| tx.set_setting("invoice_pdf_template", "visual"))
        .await;
    let design = |text: &str| {
        json!({
            "page": {"size": "A4", "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20}},
            "elements": [{"type": "text", "x": 40, "y": 40, "width": 400, "text": text,
                          "style": {"font": "Helvetica-Bold", "size": 16, "color": "#123456", "align": "left"}}]
        })
    };
    let saved = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": design("VISUAL-ONE")}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let visual_draft = add_simple_draft(&app, "INV-4003").await;
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{visual_draft}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let visual_copy = sent.json["invoice"]["sent_copies"][0]["id"]
        .as_i64()
        .unwrap();
    let saved2 = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": design("VISUAL-TWO")}),
        )
        .await;
    assert_eq!(saved2.status, 200, "{}", saved2.json);
    let visual_stored: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT doc FROM invoice_sent_copies WHERE id = ?1",
                [visual_copy],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(visual_stored.contains("VISUAL-ONE"), "{visual_stored}");
    assert!(!visual_stored.contains("VISUAL-TWO"), "{visual_stored}");
    let visual_pdf = admin
        .get(&format!(
            "/api/v1/invoices/{visual_draft}/sent-copies/{visual_copy}"
        ))
        .await;
    assert_eq!(visual_pdf.status, 200, "{}", visual_pdf.text());
    assert_eq!(&visual_pdf.body[..5], b"%PDF-");
}
