//! Tests from review 7 that stay: the faults they once showed must not come back.
use twb_core::axum::routing::post;
use twb_core::axum::{Json as AxumJson, Router};
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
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
        twb_einvoice::area(),
    ])
    .await
}

async fn set_settings(app: &TestApp, values: &[(&str, &str)]) {
    let values: Vec<(String, String)> = values
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    app.write(move |tx| {
        for (k, v) in values {
            tx.set_setting(&k, &v)?;
        }
        Ok(())
    })
    .await;
}

async fn make_client(app: &TestApp, id: i64, name: &str, custom: Value) {
    let name = name.to_owned();
    let custom = custom.to_string();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, country, address, created_at, updated_at, custom_fields)
             VALUES (?1, ?2, 'buyer@example.test', 'BE', '1 Street', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', ?3)",
            params![id, name, custom],
        )?;
        Ok(())
    })
    .await;
}

async fn make_bill(
    _app: &TestApp,
    admin: &Client,
    client_id: i64,
    entity: Option<i64>,
    printed: Option<&str>,
) -> i64 {
    let mut body = json!({
        "client_id": client_id,
        "tax_rate": "21",
        "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }]
    });
    if let Some(entity) = entity {
        body["billing_entity_id"] = json!(entity);
    }
    let reply = admin.post("/api/v1/invoices", body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().unwrap();
    if let Some(printed) = printed {
        let changed = admin
            .put(
                &format!("/api/v1/invoices/{id}"),
                json!({"printed_number": printed}),
            )
            .await;
        assert_eq!(changed.status, 200, "{}", changed.json);
    }
    id
}

#[tokio::test]
async fn inbox_detail_and_ubl_file_need_see_prices_for_amounts() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let ubl = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"
 xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2"
 xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2">
<cbc:ID>SUP-42</cbc:ID><cbc:IssueDate>2026-01-31</cbc:IssueDate>
<cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>
<cac:LegalMonetaryTotal><cbc:PayableAmount currencyID="EUR">121.00</cbc:PayableAmount></cac:LegalMonetaryTotal>
</Invoice>"#;
    let id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO peppol_inbound_documents (external_id, document_number, total_amount, ubl_xml, status, created_at, updated_at)
                 VALUES ('ext-42', 'SUP-42', 1210000, ?1, 'new', ?2, ?2)",
                params![ubl, tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let detail = member.get(&format!("/api/v1/peppol-inbox/{id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert!(detail.json["document"]["total_amount"].is_null());
    assert!(detail.json["document"]["ubl_xml"].is_null());
    assert!(!detail.json.to_string().contains("121.00"));
    let file = member.get(&format!("/api/v1/peppol-inbox/{id}/ubl")).await;
    assert_eq!(file.status, 403, "{}", file.json);
    assert!(file.json["error"].as_str().unwrap_or("").contains("prices"));
    // A person who sees prices gets the document and the XML.
    let seen = admin.get(&format!("/api/v1/peppol-inbox/{id}")).await;
    assert!(
        seen.json["document"]["ubl_xml"]
            .as_str()
            .unwrap_or("")
            .contains("121.00")
    );
    let allowed = admin.get(&format!("/api/v1/peppol-inbox/{id}/ubl")).await;
    assert_eq!(allowed.status, 200);
    assert!(allowed.text().contains("121.00"));
}

#[tokio::test]
async fn wizard_send_test_cannot_use_another_persons_bill() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(&app, 1, "Acme", Value::Null).await;
    let invoice_id = make_bill(&app, &admin, 1, None, None).await;
    let setter = app
        .with_permissions(&["manage_settings", "view_clients"])
        .await;
    assert_eq!(
        setter
            .get(&format!("/api/v1/invoices/{invoice_id}"))
            .await
            .status,
        404
    );
    let reply = setter
        .post(
            "/api/v1/peppol/setup-wizard/send-test",
            json!({"invoice_id": invoice_id}),
        )
        .await;
    assert_eq!(reply.status, 404, "{}", reply.json);
}

#[tokio::test]
async fn an_inbound_issue_date_with_multibyte_text_does_not_panic() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"
 xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
<cbc:ID>SUP-7</cbc:ID><cbc:IssueDate>2026-01-0é</cbc:IssueDate></Invoice>"#;
    let summary = twb_einvoice::inbound::parse_ubl_summary(xml);
    assert_eq!(summary.document_number.as_deref(), Some("SUP-7"));
    assert_eq!(summary.issue_date, None);
    // A good date still extracts, also with a multibyte letter after it.
    let good = xml.replace("2026-01-0é", "2026-01-05é");
    let summary = twb_einvoice::inbound::parse_ubl_summary(&good);
    assert_eq!(summary.issue_date.as_deref(), Some("2026-01-05"));
}

#[tokio::test]
async fn invoice_xml_downloads_and_datev_need_see_prices() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(
        &app,
        1,
        "Buyer",
        json!({"peppol_endpoint_id": "0208:0123456789", "peppol_scheme_id": "0208"}),
    )
    .await;
    let invoice_id = make_bill(&app, &admin, 1, None, None).await;
    let member = app.member().await;
    let member_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            params![member_id, invoice_id],
        )?;
        Ok(())
    })
    .await;
    // The owner of the bill, without see_prices, gets 403 for each XML file.
    for suffix in ["ubl", "xrechnung", "fatturapa"] {
        let reply = member
            .get(&format!("/api/v1/invoices/{invoice_id}/{suffix}"))
            .await;
        assert_eq!(reply.status, 403, "{suffix}: {}", reply.json);
        assert!(
            reply.json["error"]
                .as_str()
                .unwrap_or("")
                .contains("prices"),
            "{suffix}: {}",
            reply.json
        );
    }
    // DATEV: a manage_settings person without see_prices is refused.
    let setter = app.with_permissions(&["manage_settings"]).await;
    let denied = setter.get("/api/v1/datev/export.csv").await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    assert!(
        denied.json["error"]
            .as_str()
            .unwrap_or("")
            .contains("prices")
    );
    // A bad fiscal year start is a field error, not silently ignored.
    let bad = admin
        .get("/api/v1/datev/export.csv?fiscal_year_start=not-a-date")
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["fiscal_year_start"].is_string());
    let ok = admin
        .get("/api/v1/datev/export.csv?fiscal_year_start=2026-01-01")
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
}

#[tokio::test]
async fn a_duplicate_printed_number_can_be_confirmed_through_the_send_door() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(
        &app,
        1,
        "Peppol Buyer",
        json!({"peppol_endpoint_id": "0208:0123456789", "peppol_scheme_id": "0208"}),
    )
    .await;
    let entity = admin
        .post(
            "/api/v1/legal-entities",
            json!({"short_name": "Acme Ltd", "legal_name": "Acme Ltd"}),
        )
        .await;
    assert_eq!(entity.status, 201, "{}", entity.json);
    let entity_id = entity.json["billing_entity"]["id"]
        .as_i64()
        .or_else(|| entity.json["id"].as_i64())
        .expect("entity");
    let set = admin
        .put(
            &format!("/api/v1/legal-entities/{entity_id}"),
            json!({"short_name": "Acme Ltd", "legal_name": "Acme Ltd", "numbering": {
                "posted": true, "number_format": "ACME-{SEQ}", "printed_format": "{SEQ}",
                "reset_yearly": false, "next_seqs": {"0": "20"} }}),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.json);
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("peppol_sender_endpoint_id", "9915:987654321"),
            ("peppol_sender_scheme_id", "9915"),
            (
                "peppol_access_point_url",
                "https://access-point.example.test/send",
            ),
            ("peppol_embed_invoice_pdf", "false"),
            ("peppol_verify_after_send", "false"),
        ],
    )
    .await;
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = requests.clone();
    let router = Router::new().route(
        "/send",
        post(move |AxumJson(body): AxumJson<Value>| {
            let seen = seen.clone();
            async move {
                seen.lock()
                    .unwrap()
                    .push(body["payload"]["ubl_xml"].as_str().unwrap_or("").to_owned());
                AxumJson(json!({"message_id": "MSG-123"}))
            }
        }),
    );
    app.stand_in(router).await;

    let first = make_bill(&app, &admin, 1, Some(entity_id), None).await;
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{first}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(sent.json["invoice"]["printed_number"], "20");

    let second = make_bill(&app, &admin, 1, Some(entity_id), Some("20")).await;
    let refused = admin
        .post(&format!("/api/v1/invoices/{second}/send-peppol"), json!({}))
        .await;
    assert_eq!(refused.status, 409, "{}", refused.json);
    assert_eq!(refused.json["reason"], "duplicate_printed_number");
    assert_eq!(requests.lock().unwrap().len(), 0);
    // Sending again with the confirmation in the body works.
    let confirmed = admin
        .post(
            &format!("/api/v1/invoices/{second}/send-peppol"),
            json!({"confirm_duplicate_printed_number": "20"}),
        )
        .await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.json);
    assert_eq!(requests.lock().unwrap().len(), 1);
    // And the query parameter works as in the old API too.
    let third = make_bill(&app, &admin, 1, Some(entity_id), Some("21")).await;
    // Number 21 is free? It is the next sequence; make it a duplicate of the first bill's 20.
    let changed = admin
        .put(
            &format!("/api/v1/invoices/{third}"),
            json!({"printed_number": "20"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let via_query = admin
        .post(
            &format!("/api/v1/invoices/{third}/send-peppol?confirm_duplicate_printed_number=20"),
            json!({}),
        )
        .await;
    assert_eq!(via_query.status, 200, "{}", via_query.json);
}

#[test]
fn the_getpeppr_fingerprint_keeps_multibyte_text() {
    let xml = "<Invoice><cbc:Name>Müller GmbH</cbc:Name>\n  <cbc:Note>€ 10</cbc:Note></Invoice>";
    let fingerprint = twb_einvoice::bridge::invoice_fingerprint(xml);
    assert!(fingerprint.contains("Müller GmbH"), "{fingerprint}");
    assert!(fingerprint.contains("€ 10"), "{fingerprint}");
    assert!(!fingerprint.contains('\n'), "{fingerprint}");
    // The same invoice with other whitespace between tags gets the same key.
    let other = "<Invoice><cbc:Name>Müller GmbH</cbc:Name><cbc:Note>€ 10</cbc:Note></Invoice>";
    assert_eq!(
        twb_einvoice::bridge::idempotency_key(xml, "f.pdf", "0208:1", "20260304"),
        twb_einvoice::bridge::idempotency_key(other, "f.pdf", "0208:1", "20260304")
    );
}

#[test]
fn a_plain_peppol_address_prints_the_street_once_and_xrechnung_keeps_its_address_line() {
    use twb_einvoice::model::{EInvoice, Party};
    use twb_einvoice::ubl::{UblOptions, build_invoice};
    let supplier = Party {
        endpoint_id: "9915:1".into(),
        endpoint_scheme_id: "9915".into(),
        name: "Seller".into(),
        street: Some("Main Street 1".into()),
        address_line: Some("Main Street 1".into()),
        city: Some("Berlin".into()),
        postcode: Some("10115".into()),
        country_code: Some("DE".into()),
        ..Party::default()
    };
    let buyer = Party {
        endpoint_id: "0208:2".into(),
        endpoint_scheme_id: "0208".into(),
        name: "Buyer".into(),
        street: Some("Buyer Road 2".into()),
        address_line: Some("Buyer Road 2".into()),
        ..Party::default()
    };
    let invoice = EInvoice::default();
    let (plain, _) =
        build_invoice(&invoice, &supplier, &buyer, &[], &UblOptions::default()).expect("ubl");
    assert!(plain.contains("Main Street 1"));
    assert!(!plain.contains("<cac:AddressLine>"), "{plain}");
    let structured = UblOptions {
        structured_address: true,
        ..UblOptions::default()
    };
    let (xr, _) = build_invoice(&invoice, &supplier, &buyer, &[], &structured).expect("ubl");
    assert!(xr.contains("<cac:AddressLine>"), "{xr}");
}

#[tokio::test]
async fn the_inbox_poll_job_reports_its_failure() {
    let app = app().await;
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("peppol_inbox_enabled", "true"),
            ("peppol_provider", "letspeppol"),
            (
                "peppol_access_point_url",
                "https://bridge.example.test/send",
            ),
        ],
    )
    .await;
    let router = Router::new().route(
        "/inbox",
        post(|| async {
            (
                twb_core::axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "down",
            )
        }),
    );
    app.stand_in(router).await;
    let outcome = twb_core::jobs::run_job(&app.app, "poll_peppol_inbox").await;
    assert!(outcome.is_err(), "a failed inbox poll must fail the job");
    let failed: bool = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT ok = 0 FROM core_job_runs WHERE name = 'poll_peppol_inbox'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(failed);
}

#[tokio::test]
async fn the_compliance_warnings_name_a_missing_company_tax_id() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(
        &app,
        1,
        "Peppol Buyer",
        json!({"peppol_endpoint_id": "0208:0123456789", "peppol_scheme_id": "0208"}),
    )
    .await;
    let invoice_id = make_bill(&app, &admin, 1, None, None).await;
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("invoices_peppol_compliant", "true"),
            ("peppol_sender_endpoint_id", "9915:987654321"),
            ("peppol_sender_scheme_id", "9915"),
            ("company_tax_id", ""),
        ],
    )
    .await;
    let status = admin
        .get(&format!("/api/v1/invoices/{invoice_id}/einvoice"))
        .await;
    assert_eq!(status.status, 200, "{}", status.json);
    let warnings = status.json["peppol_compliance_warnings"]
        .as_array()
        .expect("warnings");
    assert!(
        warnings.iter().any(|w| w
            .as_str()
            .unwrap_or("")
            .contains("Company Tax ID (VAT) is missing")),
        "{warnings:?}"
    );
    set_settings(&app, &[("company_tax_id", "BE0123456789")]).await;
    let status = admin
        .get(&format!("/api/v1/invoices/{invoice_id}/einvoice"))
        .await;
    let warnings = status.json["peppol_compliance_warnings"]
        .as_array()
        .expect("warnings");
    assert!(
        !warnings
            .iter()
            .any(|w| w.as_str().unwrap_or("").contains("Company Tax ID")),
        "{warnings:?}"
    );
}
