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
