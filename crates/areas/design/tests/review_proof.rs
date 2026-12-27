//! Tests from review 7 that stay: the faults they once showed must not come back.
use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_design::area(),
        twb_users::area(),
    ])
    .await
}

async fn add_bill(app: &TestApp, two_rates: bool) -> i64 {
    let number = {
        static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1000);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    };
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, email, address, vat_id, country, created_at, updated_at)
             VALUES (?2, ?3, '1 Example Street', 'GB123456789', 'GB', ?1, ?1)",
            params![now, format!("Client {number}"), format!("client{number}@example.test")],
        )?;
        let client_id = tx.last_insert_rowid();
        if two_rates {
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, client_address,
                     issue_date, due_date, status, subtotal, tax_rate, tax_amount, total_amount, currency_code,
                     created_by, created_at, updated_at)
                 VALUES (?3, ?1, 'Example Client', 'client@example.test', '1 Example Street',
                     '2026-03-01', '2026-03-31', 'draft', 3000000, 200000, 400000, 3400000, 'EUR', 1, ?2, ?2)",
                params![client_id, now, format!("INV-2{number}")],
            )?;
        } else {
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, client_address,
                     issue_date, due_date, status, subtotal, tax_rate, tax_amount, total_amount, currency_code,
                     created_by, created_at, updated_at)
                 VALUES (?3, ?1, 'Example Client', 'client@example.test', '1 Example Street',
                     '2026-03-01', '2026-03-31', 'draft', 2200000, 200000, 440000, 2640000, 'EUR', 1, ?2, ?2)",
                params![client_id, now, format!("INV-1{number}")],
            )?;
        }
        let invoice_id = tx.last_insert_rowid();
        if two_rates {
            tx.execute(
                "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, tax_rate, kind, position, created_at)
                 VALUES (?1, 'At 20', 10000, 1000000, 1000000, 200000, 'manual', 0, ?2)",
                params![invoice_id, now],
            )?;
            tx.execute(
                "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, tax_rate, kind, position, created_at)
                 VALUES (?1, 'At 10', 10000, 2000000, 2000000, 100000, 'manual', 1, ?2)",
                params![invoice_id, now],
            )?;
        } else {
            tx.execute(
                "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, position, created_at)
                 VALUES (?1, 'Design work', 10000, 1000000, 1000000, 'manual', 0, ?2)",
                params![invoice_id, now],
            )?;
        }
        Ok(invoice_id)
    })
    .await
}

async fn set_status(app: &TestApp, id: i64, status: &'static str) {
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = ?1 WHERE id = ?2",
            params![status, id],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn a_draft_bill_for_email_has_no_draft_status_in_the_design_area() {
    let app = app().await;
    let _admin = app.admin().await;
    let id = add_bill(&app, false).await;
    let (design_status, bills_status) = app
        .read(move |r| {
            let c = twb_design::doc::collect(r, id, "%d.%m.%Y", true)?;
            let b = twb_bills::pdf::collect(r, id, true)?;
            Ok((format!("{:?}", c.doc.status), format!("{:?}", b.doc.status)))
        })
        .await;
    assert_eq!(design_status, "None");
    assert_eq!(bills_status, "None");
    // As a draft (not as sent) it keeps its DRAFT status.
    let id2 = add_bill(&app, false).await;
    let plain = app
        .read(move |r| {
            Ok(format!(
                "{:?}",
                twb_design::doc::collect(r, id2, "%d.%m.%Y", false)?
                    .doc
                    .status
            ))
        })
        .await;
    assert_eq!(plain, "Some(Draft)");
}

#[tokio::test]
async fn an_invalid_date_format_is_refused_and_an_old_bad_one_does_not_panic() {
    let app = app().await;
    let admin = app.admin().await;
    let design = twb_design::default::default_template("A4");
    let saved = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": design, "date_format": "%Q"}),
        )
        .await;
    assert_eq!(saved.status, 400, "{}", saved.json);
    assert!(saved.json["fields"]["date_format"].is_string());
    let good = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": twb_design::default::default_template("A4"), "date_format": "%d.%m.%Y"}),
        )
        .await;
    assert_eq!(good.status, 200, "{}", good.json);
    // A stored bad pattern from an older database falls back instead of panicking.
    let id = add_bill(&app, false).await;
    let (status, date) = app
        .read(move |r| {
            let c = twb_design::doc::collect(r, id, "%Q", false)?;
            Ok((format!("{:?}", c.doc.status), c.doc.issue_date))
        })
        .await;
    assert_eq!(status, "Some(Draft)");
    assert_eq!(date, "2026-03-01");
}

#[tokio::test]
async fn two_first_tax_rates_stay_first_tax_rows_in_the_html_context() {
    let app = app().await;
    let _admin = app.admin().await;
    let id = add_bill(&app, true).await;
    let doc = app
        .read(move |r| Ok(twb_design::doc::collect(r, id, "%d.%m.%Y", false)?.doc))
        .await;
    let template = "{{ invoice.has_second_tax }}|{{ invoice.tax2_rate }}|{{ invoice.tax_lines[0].kind }}|{{ invoice.tax_lines[1].kind }}|{{ invoice.tax_lines[0].taxable }}|{{ invoice.tax_lines[1].taxable }}|{{ invoice.tax_lines[1].rate }}";
    let text =
        twb_pdf::render_html_preview(&doc, template, "A4", "%d.%m.%Y", None).expect("html preview");
    assert_eq!(
        text, "False|None|first|first|200.0|100.0|20.0",
        "got {text}"
    );
    let rows: Vec<(Option<String>, String)> = app
        .read(move |r| {
            let c = twb_design::doc::collect(r, id, "%d.%m.%Y", false)?;
            Ok(c.doc
                .taxes
                .iter()
                .map(|t| (t.kind.clone(), t.rate.clone().unwrap_or_default()))
                .collect())
        })
        .await;
    assert_eq!(
        rows,
        vec![
            (Some("first".to_owned()), "10.00".to_owned()),
            (Some("first".to_owned()), "20.00".to_owned())
        ]
    );
}

#[tokio::test]
async fn a_frozen_html_template_keeps_the_look_it_was_frozen_with() {
    let app = app().await;
    let admin = app.admin().await;
    let created = admin
        .post(
            "/api/v1/invoice-look-templates",
            json!({"name": "Plain", "html": "", "look": {"preset": "classic", "font": "sans"}}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template_id = created.json["template"]["id"].as_i64().unwrap();
    let id = add_bill(&app, false).await;
    let version_id: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT current_version_id FROM invoice_html_templates WHERE id = ?1",
                [template_id],
                |x| x.get(0),
            )?)
        })
        .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'sent', pdf_template_ref = ?1, pdf_template_version_id = ?2 WHERE id = ?3",
            params![format!("html:{template_id}"), version_id, id],
        )?;
        Ok(())
    })
    .await;
    // The office changes the template look after the bill left draft.
    let changed = admin
        .put(
            &format!("/api/v1/invoice-look-templates/{template_id}"),
            json!({"name": "Plain", "html": "", "look": {"preset": "warm", "font": "serif"}}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let resolved = app
        .read(move |r| twb_design::templates::resolve_invoice_template(r, id))
        .await;
    let look = resolved.look.expect("frozen look");
    assert_eq!(look.preset.as_deref(), Some("classic"));
    assert_eq!(look.font.as_deref(), Some("sans"));
    // Deleting the template does not change the frozen bill either.
    let deleted = admin
        .delete(&format!("/api/v1/invoice-look-templates/{template_id}"))
        .await;
    assert!(
        deleted.status == 200 || deleted.status == 204,
        "{}",
        deleted.status
    );
    let resolved = app
        .read(move |r| twb_design::templates::resolve_invoice_template(r, id))
        .await;
    assert_eq!(resolved.reference, format!("html:{template_id}"));
    assert_eq!(
        resolved.look.as_ref().and_then(|l| l.preset.as_deref()),
        Some("classic")
    );
}

#[tokio::test]
async fn the_office_date_style_is_used_when_the_template_has_the_factory_default() {
    let app = app().await;
    let _admin = app.admin().await;
    app.write(|tx| {
        tx.set_setting("date_format", "DD/MM/YYYY")?;
        Ok(())
    })
    .await;
    let id = add_bill(&app, false).await;
    let (office, custom, stored) = app
        .read(move |r| {
            let office = twb_design::doc::date_pattern(r, Some("%d.%m.%Y"))?;
            let custom = twb_design::doc::date_pattern(r, Some("%Y-%m-%d"))?;
            let stored = r
                .query_row(
                    "SELECT date_format FROM invoice_pdf_templates WHERE page_size = 'A4'",
                    [],
                    |x| x.get::<_, String>(0),
                )
                .ok();
            Ok((office, custom, stored))
        })
        .await;
    assert_eq!(office, "%d/%m/%Y");
    assert_eq!(custom, "%Y-%m-%d");
    let rendered = app
        .read(move |r| {
            Ok(twb_design::doc::collect(r, id, &office, false)?
                .doc
                .issue_date)
        })
        .await;
    assert_eq!(rendered, "01/03/2026");
    let _ = stored;
}

#[tokio::test]
async fn a_cancelled_or_sent_bill_keeps_its_status_text_in_the_html_context() {
    let app = app().await;
    let _admin = app.admin().await;
    let cancelled = add_bill(&app, false).await;
    set_status(&app, cancelled, "cancelled").await;
    let sent = add_bill(&app, false).await;
    set_status(&app, sent, "sent").await;
    for (id, expected, variant) in [
        (cancelled, "cancelled", "Some(Cancelled)"),
        (sent, "sent", "Some(Sent)"),
    ] {
        let (status, text) = app
            .read(move |r| {
                let c = twb_design::doc::collect(r, id, "%d.%m.%Y", false)?;
                let status = format!("{:?}", c.doc.status);
                let text = twb_pdf::render_html_preview(
                    &c.doc,
                    "{{ invoice.status }}",
                    "A4",
                    "%d.%m.%Y",
                    None,
                )
                .map_err(twb_core::Error::internal)?;
                Ok((status, text))
            })
            .await;
        assert_eq!(status, variant);
        assert_eq!(text, expected);
    }
}

#[tokio::test]
async fn a_design_preview_needs_see_prices() {
    let app = app().await;
    let _admin = app.admin().await;
    let setter = app.with_permissions(&["manage_settings"]).await;
    let design = twb_design::default::default_template("A4");
    for (path, body) in [
        (
            "/api/v1/invoice-pdf-templates/A4/preview".to_owned(),
            json!({"template_json": design}),
        ),
        (
            "/api/v1/bill-design/preview".to_owned(),
            json!({"preset": "modern"}),
        ),
        (
            "/api/v1/invoice-look-templates/preview-html".to_owned(),
            json!({"html": "<p>{{ invoice.total_amount }}</p>"}),
        ),
        (
            "/api/v1/invoice-look-templates/preview-pdf".to_owned(),
            json!({"html": "<p>{{ invoice.total_amount }}</p>"}),
        ),
    ] {
        let reply = setter.post(&path, body).await;
        assert_eq!(reply.status, 403, "{path}: {}", reply.json);
        assert!(
            reply.json["error"]
                .as_str()
                .unwrap_or("")
                .contains("prices"),
            "{path}: {}",
            reply.json
        );
    }
}

#[tokio::test]
async fn creating_the_default_template_is_logged_as_created() {
    let app = app().await;
    let admin = app.admin().await;
    let saved = admin
        .put(
            "/api/v1/invoice-pdf-templates/A4",
            json!({"template_json": twb_design::default::default_template("A4"), "date_format": "%d.%m.%Y"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let actions: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'invoice_pdf_template' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(actions, vec!["created"]);
}
