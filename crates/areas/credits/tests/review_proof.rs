//! Tests from review 7 that stay: the faults they once showed must not come back.
use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

const BASE: &str = "/api/v1/credit-notes";
const INVOICES: &str = "/api/v1/invoices";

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
        twb_bills::area(),
        twb_stock::area(),
        twb_credits::area(),
        twb_payments::area(),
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

async fn sent_bill(_app: &TestApp, who: &twb_core::testing::Client) -> i64 {
    let reply = who
        .post(
            INVOICES,
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().unwrap();
    let sent = who
        .post(
            &format!("{INVOICES}/{id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

fn note_id(reply: &twb_core::testing::Reply) -> i64 {
    let v = &reply.json;
    v["credit_note"]["note"]["id"]
        .as_i64()
        .or_else(|| v["credit_note"]["id"].as_i64())
        .unwrap_or_else(|| panic!("id in {v}"))
}

#[tokio::test]
async fn an_amount_credit_by_the_invoice_owner_without_see_prices_works_and_hides_money() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(&app, &admin).await;
    let member = app.member().await;
    let member_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            params![member_id, invoice],
        )?;
        Ok(())
    })
    .await;

    let created = member
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 50, "reason": "goodwill"}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = note_id(&created);
    // The reply hides all money, tax_lines.taxable too.
    assert!(created.json["credit_note"]["total_amount"].is_null());
    assert!(created.json["credit_note"]["tax_lines"][0]["taxable"].is_null());

    // A change of the amount is kept and rounded to the currency decimals.
    let patched = member
        .patch(&format!("{BASE}/{id}"), json!({"amount": 20.5}))
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    let stored: i64 = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT amount FROM credit_notes WHERE id = ?1", [id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(stored, 205_000);
    let seen = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(seen.json["credit_note"]["amount"], 20.5);
    assert_eq!(seen.json["credit_note"]["total_amount"], 20.5);
}

#[tokio::test]
async fn all_credits_of_a_bill_together_never_go_over_its_total() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(&app, &admin).await;
    let first = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 30, "reason": "part"}),
        )
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    // A full credit after 30 would credit 130 of a 100 bill.
    let second = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "full", "reason": "rest"}),
        )
        .await;
    assert_eq!(second.status, 409, "{}", second.json);
    assert_eq!(second.json["reason"], "over_amount");
    // An amount credit that would go over the rest is refused too.
    let over = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 71}),
        )
        .await;
    assert_eq!(over.status, 409, "{}", over.json);
    // The rest is fine, and then nothing more.
    let rest = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 70}),
        )
        .await;
    assert_eq!(rest.status, 201, "{}", rest.json);
    let more = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 1}),
        )
        .await;
    assert_eq!(more.status, 409, "{}", more.json);
    let credited: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT coalesce(sum(total_amount), 0) FROM credit_notes WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(credited, 1_000_000);
}

#[tokio::test]
async fn the_fatturapa_credit_line_has_its_discount_and_two_decimals() {
    let app = app().await;
    let admin = app.admin().await;
    let bill = admin
        .post(
            INVOICES,
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "discount_percent": "10",
                "lines": [{ "description": "Work", "quantity": "2", "unit_price": "100" }]
            }),
        )
        .await;
    assert_eq!(bill.status, 201, "{}", bill.json);
    let invoice = bill.json["invoice"]["id"].as_i64().unwrap();
    let sent = admin
        .post(
            &format!("{INVOICES}/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let full = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "full", "reason": "cancel"}),
        )
        .await;
    assert_eq!(full.status, 201, "{}", full.json);
    let cn_id = note_id(&full);
    let xml = admin.get(&format!("{BASE}/{cn_id}/fatturapa")).await.text();
    let line = xml
        .split("<DettaglioLinee>")
        .nth(1)
        .unwrap_or("")
        .split("</DettaglioLinee>")
        .next()
        .unwrap_or("")
        .to_owned();
    assert!(
        line.contains(
            "<ScontoMaggiorazione><Tipo>SC</Tipo><Importo>20.00</Importo></ScontoMaggiorazione>"
        ),
        "got {line}"
    );
    assert!(
        line.contains("<PrezzoTotale>180.00</PrezzoTotale>"),
        "got {line}"
    );
    assert!(!line.contains("180.0000"), "got {line}");
}

#[tokio::test]
async fn a_multibyte_vat_id_does_not_panic_the_fatturapa_download() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, vat_id, created_at, updated_at, custom_fields)
             VALUES (2, 'Bolt MB', NULL, 'A€123', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    let bill = admin
        .post(
            INVOICES,
            json!({
                "client_id": 2,
                "tax_rate": "0",
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }]
            }),
        )
        .await;
    assert_eq!(bill.status, 201, "{}", bill.json);
    let invoice = bill.json["invoice"]["id"].as_i64().unwrap();
    let sent = admin
        .post(
            &format!("{INVOICES}/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let created = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 10}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let cn_id = note_id(&created);
    let reply = admin.get(&format!("{BASE}/{cn_id}/fatturapa")).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(reply.text().contains("<IdCodice>A€123</IdCodice>") || reply.text().contains("A€123"));
}

#[tokio::test]
async fn the_fatturapa_header_follows_the_old_precedence() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, vat_id, country, created_at, updated_at, custom_fields)
             VALUES (3, 'Buyer FR', NULL, 'FR12345678901', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    app.write(|tx| {
        for (key, value) in [
            ("sdi_transmitter_id", "IT99999999999"),
            ("company_codice_fiscale", "RSSMRA80A01H501U"),
            ("company_tax_id", "IT01234567890"),
            ("invoices_default_vat_category", "E"),
            ("invoices_default_vat_exemption_code", "N4"),
            ("invoices_default_vat_exemption_reason", "Art. 10 esente"),
        ] {
            tx.set_setting(key, value)?;
        }
        Ok(())
    })
    .await;
    let bill = admin
        .post(
            INVOICES,
            json!({
                "client_id": 3,
                "tax_rate": "0",
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }]
            }),
        )
        .await;
    assert_eq!(bill.status, 201, "{}", bill.json);
    let invoice = bill.json["invoice"]["id"].as_i64().unwrap();
    let sent = admin
        .post(
            &format!("{INVOICES}/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let created = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 10}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let xml = admin
        .get(&format!("{BASE}/{}/fatturapa", note_id(&created)))
        .await
        .text();
    // The separate transmitter id wins over the company tax id.
    assert!(
        xml.contains(
            "<IdTrasmittente><IdPaese>IT</IdPaese><IdCodice>99999999999</IdCodice></IdTrasmittente>"
        ),
        "got {xml}"
    );
    // An individual codice fiscale keeps its letters in the seller block.
    assert!(
        xml.contains("<CodiceFiscale>RSSMRA80A01H501U</CodiceFiscale>"),
        "got {xml}"
    );
    // The buyer country follows the VAT prefix when the client has none.
    assert!(
        xml.contains(
            "<IdFiscaleIVA><IdPaese>FR</IdPaese><IdCodice>12345678901</IdCodice></IdFiscaleIVA>"
        ),
        "got {xml}"
    );
    assert!(xml.contains("<Nazione>FR</Nazione>"), "got {xml}");
    // The default exemption code and reason are used.
    assert!(xml.contains("<Natura>N4</Natura>"), "got {xml}");
    assert!(
        xml.contains("<RiferimentoNormativo>Art. 10 esente</RiferimentoNormativo>"),
        "got {xml}"
    );
}

#[tokio::test]
async fn the_fatturapa_names_fall_back_to_company_and_customer() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at, custom_fields)
             VALUES (4, '', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    app.write(|tx| {
        tx.set_setting("company_name", "")?;
        Ok(())
    })
    .await;
    let bill = admin
        .post(
            INVOICES,
            json!({
                "client_id": 4,
                "tax_rate": "0",
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }]
            }),
        )
        .await;
    assert_eq!(bill.status, 201, "{}", bill.json);
    let invoice = bill.json["invoice"]["id"].as_i64().unwrap();
    let sent = admin
        .post(
            &format!("{INVOICES}/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let created = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 10}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let xml = admin
        .get(&format!("{BASE}/{}/fatturapa", note_id(&created)))
        .await
        .text();
    assert!(
        xml.contains("<Denominazione>Company</Denominazione>"),
        "got {xml}"
    );
    assert!(
        xml.contains("<Denominazione>Customer</Denominazione>"),
        "got {xml}"
    );
}

#[tokio::test]
async fn credit_note_documents_need_see_prices() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let invoice = sent_bill(&app, &admin).await;
    let member_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            params![member_id, invoice],
        )?;
        Ok(())
    })
    .await;
    let created = member
        .post(
            BASE,
            json!({"invoice_id": invoice, "kind": "amount", "amount": 10}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = note_id(&created);
    for suffix in ["pdf", "ubl", "fatturapa"] {
        let reply = member.get(&format!("{BASE}/{id}/{suffix}")).await;
        assert_eq!(reply.status, 403, "{suffix}: {}", reply.json);
        assert!(
            reply.json["error"]
                .as_str()
                .unwrap_or("")
                .contains("prices"),
            "{suffix}: {}",
            reply.json
        );
        let allowed = admin.get(&format!("{BASE}/{id}/{suffix}")).await;
        assert_eq!(allowed.status, 200, "{suffix}");
    }
}
