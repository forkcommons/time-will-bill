//! Credits through the real doors: full, partial and amount credit notes, the refusals the old
//! program lacked, issuance, the documents and who may see what. Clock: 2026-03-04 10:00 UTC, EUR.

use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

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
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL),
                    (2, 'Bolt', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

fn id(v: &Value) -> i64 {
    v["id"].as_i64().expect("id")
}

fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or_else(|| panic!("no number: {v}"))
}

/// A bill with the given lines, sent so a credit note can be written against it.
async fn sent_bill(who: &Client, body: Value) -> i64 {
    let reply = who.post(INVOICES, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let invoice = id(&reply.json["invoice"]);
    let sent = who
        .post(
            &format!("{INVOICES}/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    invoice
}

async fn lines_of(who: &Client, invoice: i64) -> Vec<Value> {
    let reply = who.get(&format!("{INVOICES}/{invoice}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    reply.json["invoice"]["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

async fn credit(who: &Client, body: Value) -> (u16, Value) {
    let reply = who.post(BASE, body).await;
    (reply.status, reply.json)
}

#[tokio::test]
async fn a_full_credit_copies_the_bill_has_its_own_number_and_cancels_the_bill() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "21",
            "discount_percent": "10",
            "lines": [
                { "description": "One", "quantity": "2", "unit_price": "100" },
                { "description": "Two", "quantity": "1", "unit_price": "50", "tax_rate": "9" }
            ],
        }),
    )
    .await;
    let (status, reply) = credit(
        &admin,
        json!({ "invoice_id": invoice, "kind": "full", "reason": "Wrong", "auto_issue": true }),
    )
    .await;
    assert_eq!(status, 201, "{reply}");
    let cn = &reply["credit_note"];
    assert_eq!(cn["credit_number"], "CN-2026-001");
    assert_eq!(cn["status"], "issued");
    assert_eq!(cn["issue_date"], "2026-03-04");
    assert_eq!(num(&cn["subtotal"]), 225.0);
    assert_eq!(num(&cn["tax_amount"]), 41.85);
    assert_eq!(num(&cn["total_amount"]), 266.85);
    let items = cn["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["description"], "One");
    assert_eq!(num(&items[0]["total_amount"]), 180.0);
    assert_eq!(num(&items[0]["discount_amount"]), 20.0);
    assert_eq!(items[0]["tax_rate"], Value::Null);
    assert_eq!(num(&items[1]["total_amount"]), 45.0);
    assert_eq!(num(&items[1]["discount_amount"]), 5.0);
    assert_eq!(num(&items[1]["tax_rate"]), 9.0);
    let tax_lines = cn["tax_lines"].as_array().expect("tax lines");
    assert_eq!(tax_lines.len(), 2);
    assert_eq!(num(&tax_lines[0]["rate"]), 9.0);
    assert_eq!(num(&tax_lines[0]["amount"]), 4.05);
    assert_eq!(num(&tax_lines[1]["rate"]), 21.0);
    assert_eq!(num(&tax_lines[1]["amount"]), 37.8);
    // The bill is cancelled and owes nothing.
    let bill = admin.get(&format!("{INVOICES}/{invoice}")).await;
    assert_eq!(bill.json["invoice"]["status"], "cancelled");
    assert_eq!(num(&bill.json["invoice"]["outstanding"]), 0.0);
    // The creation event is written.
    let events = app.events().await;
    assert!(events.iter().any(|(name, data)| {
        name == "credit_note.created" && data["credit_number"] == "CN-2026-001"
    }));
}

#[tokio::test]
async fn a_partial_credit_shares_discounts_and_refuses_more_than_is_open() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "21",
            "discount_percent": "10",
            "lines": [
                { "description": "Big", "quantity": "2", "unit_price": "100" },
                { "description": "Middle", "quantity": "1", "unit_price": "50" },
                { "description": "Odd", "quantity": "1", "unit_price": "33.33" }
            ],
        }),
    )
    .await;
    let lines = lines_of(&admin, invoice).await;
    let big = id(&lines[0]);
    let middle = id(&lines[1]);
    let (status, first) = credit(
        &admin,
        json!({
            "invoice_id": invoice,
            "kind": "partial",
            "items": [{ "invoice_item_id": big, "quantity": "1" }],
            "reason": "Half big",
            "auto_issue": true,
        }),
    )
    .await;
    assert_eq!(status, 201, "{first}");
    let cn = &first["credit_note"];
    assert_eq!(num(&cn["subtotal"]), 90.0);
    assert_eq!(num(&cn["tax_amount"]), 18.9);
    assert_eq!(num(&cn["total_amount"]), 108.9);
    assert_eq!(num(&cn["items"][0]["discount_amount"]), 10.0);
    // The rest of the line is open; asking for it again (2) is refused.
    let (status, over) = credit(
        &admin,
        json!({
            "invoice_id": invoice,
            "kind": "partial",
            "items": [{ "invoice_item_id": big, "quantity": "2" }],
            "auto_issue": false,
        }),
    )
    .await;
    assert_eq!(status, 409, "{over}");
    assert_eq!(over["reason"], "over_quantity");
    // An unknown line is refused.
    let (status, unknown) = credit(
        &admin,
        json!({
            "invoice_id": invoice,
            "kind": "partial",
            "items": [{ "invoice_item_id": 999_999, "quantity": "1" }],
        }),
    )
    .await;
    assert_eq!(status, 400, "{unknown}");
    assert!(
        unknown["fields"].get("invoice_item_id").is_some(),
        "{unknown}"
    );
    // The second line, with no quantity: all of it.
    let (status, second) = credit(
        &admin,
        json!({
            "invoice_id": invoice,
            "kind": "partial",
            "items": [{ "invoice_item_id": middle }],
            "reason": "Middle line",
            "auto_issue": false,
        }),
    )
    .await;
    assert_eq!(status, 201, "{second}");
    assert_eq!(second["credit_note"]["status"], "draft");
    assert_eq!(second["credit_note"]["issue_date"], Value::Null);
    assert_eq!(num(&second["credit_note"]["total_amount"]), 54.45);
    // Draft credit notes lower what is open too.
    let bill = admin.get(&format!("{INVOICES}/{invoice}")).await;
    assert_eq!(bill.json["invoice"]["status"], "sent");
    assert_eq!(num(&bill.json["invoice"]["outstanding"]), 145.2);
}

#[tokio::test]
async fn an_amount_credit_has_no_tax_and_is_refused_over_the_open_amount() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "21",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let (status, reply) = credit(
        &admin,
        json!({
            "invoice_id": invoice,
            "kind": "amount",
            "amount": "50",
            "reason": "Goodwill",
            "description": "Goodwill credit",
            "auto_issue": true,
        }),
    )
    .await;
    assert_eq!(status, 201, "{reply}");
    let cn = &reply["credit_note"];
    assert_eq!(cn["status"], "issued");
    assert_eq!(num(&cn["total_amount"]), 50.0);
    assert_eq!(num(&cn["tax_amount"]), 0.0);
    assert_eq!(num(&cn["tax_rate"]), 0.0);
    assert_eq!(cn["items"][0]["description"], "Goodwill credit");
    assert_eq!(num(&cn["tax_lines"][0]["taxable"]), 50.0);
    let (status, over) = credit(
        &admin,
        json!({ "invoice_id": invoice, "kind": "amount", "amount": "80" }),
    )
    .await;
    assert_eq!(status, 409, "{over}");
    assert_eq!(over["reason"], "over_amount");
    // The old API shape (no kind) is an amount credit.
    let (status, old_style) = credit(
        &admin,
        json!({ "invoice_id": invoice, "amount": "20", "reason": "Small" }),
    )
    .await;
    assert_eq!(status, 201, "{old_style}");
    assert_eq!(old_style["credit_note"]["status"], "draft");
    let (status, bad) = credit(
        &admin,
        json!({ "invoice_id": invoice, "kind": "amount", "amount": "0" }),
    )
    .await;
    assert_eq!(status, 400, "{bad}");
    let (status, missing) = credit(&admin, json!({ "invoice_id": invoice })).await;
    assert_eq!(status, 400, "{missing}");
    assert!(missing["fields"].get("amount").is_some(), "{missing}");
}

#[tokio::test]
async fn a_full_credit_cancels_a_paid_bill_too() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let paid = admin
        .post(
            "/api/v1/payments",
            json!({ "invoice_id": invoice, "amount": "100", "payment_date": "2026-03-04" }),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);
    let bill = admin.get(&format!("{INVOICES}/{invoice}")).await;
    assert_eq!(bill.json["invoice"]["status"], "paid");
    let (status, reply) = credit(
        &admin,
        json!({ "invoice_id": invoice, "kind": "full", "reason": "Goodwill", "auto_issue": true }),
    )
    .await;
    assert_eq!(status, 201, "{reply}");
    assert_eq!(reply["credit_note"]["total_amount"], 100.0);
    let bill = admin.get(&format!("{INVOICES}/{invoice}")).await;
    assert_eq!(bill.json["invoice"]["status"], "cancelled");
    assert_eq!(num(&bill.json["invoice"]["outstanding"]), 0.0);
}

#[tokio::test]
async fn a_draft_credit_note_can_be_changed_and_deleted_but_an_issued_one_cannot() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "10",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let lines = lines_of(&admin, invoice).await;
    let (_, reply) = credit(
        &admin,
        json!({
            "invoice_id": invoice,
            "kind": "partial",
            "items": [{ "invoice_item_id": id(&lines[0]), "quantity": "1" }],
            "auto_issue": false,
        }),
    )
    .await;
    let cn_id = id(&reply["credit_note"]);
    // A draft can be changed: the sums follow.
    let changed = admin
        .patch(
            &format!("{BASE}/{cn_id}"),
            json!({ "reason": "Changed", "tax_rate": "5" }),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["credit_note"]["reason"], "Changed");
    assert_eq!(num(&changed.json["credit_note"]["tax_amount"]), 5.0);
    assert_eq!(num(&changed.json["credit_note"]["total_amount"]), 105.0);
    // Wrong tax rate is refused.
    let bad = admin
        .patch(&format!("{BASE}/{cn_id}"), json!({ "tax_rate": "-1" }))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    let issued = admin
        .post(&format!("{BASE}/{cn_id}/issue"), json!({}))
        .await;
    assert_eq!(issued.status, 200, "{}", issued.json);
    assert_eq!(issued.json["credit_note"]["status"], "issued");
    assert_eq!(issued.json["credit_note"]["issue_date"], "2026-03-04");
    // Issuing again changes nothing.
    let again = admin
        .post(&format!("{BASE}/{cn_id}/issue"), json!({}))
        .await;
    assert_eq!(again.status, 200, "{}", again.json);
    assert_eq!(again.json["credit_note"]["status"], "issued");
    // An issued credit note is neither changed nor deleted.
    let changed = admin
        .patch(&format!("{BASE}/{cn_id}"), json!({ "reason": "Too late" }))
        .await;
    assert_eq!(changed.status, 409, "{}", changed.json);
    let deleted = admin.delete(&format!("{BASE}/{cn_id}")).await;
    assert_eq!(deleted.status, 409, "{}", deleted.json);
    assert_eq!(admin.get(&format!("{BASE}/{cn_id}")).await.status, 200);
    // List shows it.
    let list = admin.get(&format!("{BASE}?invoice_id={invoice}")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["pagination"]["total"], 1);
    assert_eq!(list.json["credit_notes"][0]["id"], cn_id);

    // A draft amount credit note can be deleted.
    let other = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "50" }],
        }),
    )
    .await;
    let (_, draft) = credit(
        &admin,
        json!({ "invoice_id": other, "kind": "amount", "amount": "10", "auto_issue": false }),
    )
    .await;
    let draft_id = id(&draft["credit_note"]);
    let deleted = admin.delete(&format!("{BASE}/{draft_id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(admin.get(&format!("{BASE}/{draft_id}")).await.status, 404);
}

#[tokio::test]
async fn the_pdf_ubl_and_fatturapa_documents_are_built() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "21",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let (_, reply) = credit(
        &admin,
        json!({ "invoice_id": invoice, "kind": "amount", "amount": "50", "reason": "Goodwill", "auto_issue": true }),
    )
    .await;
    let cn_id = id(&reply["credit_note"]);
    let pdf = admin.get(&format!("{BASE}/{cn_id}/pdf")).await;
    assert_eq!(pdf.status, 200, "{}", pdf.text());
    assert_eq!(&pdf.body[..5], b"%PDF-");
    let ubl = admin.get(&format!("{BASE}/{cn_id}/ubl")).await;
    assert_eq!(ubl.status, 200, "{}", ubl.text());
    let xml = ubl.text();
    assert!(xml.contains("CreditNoteTypeCode>381"), "{xml}");
    assert!(xml.contains("BillingReference"), "{xml}");
    assert!(xml.contains("CN-2026-001"), "{xml}");
    let fattura = admin.get(&format!("{BASE}/{cn_id}/fatturapa")).await;
    assert_eq!(fattura.status, 200, "{}", fattura.text());
    let xml = fattura.text();
    assert!(xml.contains("TD04"), "{xml}");
    assert!(xml.contains("DatiFattureCollegate"), "{xml}");
    // A second tax cannot be in an electronic credit note.
    let second = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "10",
            "tax2_rate": "5",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let (_, second_cn) = credit(
        &admin,
        json!({ "invoice_id": second, "kind": "amount", "amount": "10" }),
    )
    .await;
    let second_id = id(&second_cn["credit_note"]);
    assert_eq!(
        admin.get(&format!("{BASE}/{second_id}/ubl")).await.status,
        400
    );
    assert_eq!(
        admin
            .get(&format!("{BASE}/{second_id}/fatturapa"))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn another_persons_credit_note_is_not_found_and_prices_are_hidden() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    // A member cannot credit a bill of another person.
    let (status, denied) = credit(
        &member,
        json!({ "invoice_id": invoice, "kind": "amount", "amount": "10" }),
    )
    .await;
    assert_eq!(status, 404, "{denied}");
    let (_, reply) = credit(
        &admin,
        json!({ "invoice_id": invoice, "kind": "amount", "amount": "10" }),
    )
    .await;
    let cn_id = id(&reply["credit_note"]);
    assert_eq!(member.get(&format!("{BASE}/{cn_id}")).await.status, 404);
    assert_eq!(member.delete(&format!("{BASE}/{cn_id}")).await.status, 404);
    assert_eq!(
        member
            .post(&format!("{BASE}/{cn_id}/issue"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(member.get(BASE).await.json["pagination"]["total"], 0);
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    // An API key needs the right scope.
    let read_only = app.api_key(&admin, &["read:invoices"]).await;
    assert_eq!(read_only.get(BASE).await.status, 200);
    let (status, _) = credit(
        &read_only,
        json!({ "invoice_id": invoice, "kind": "amount", "amount": "1" }),
    )
    .await;
    assert_eq!(status, 403);
    // The member's own credit note shows no money (no prices for a member).
    let own_bill = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let owner = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            twb_core::rusqlite::params![owner, own_bill],
        )?;
        Ok(())
    })
    .await;
    let (status, own) = credit(
        &member,
        json!({ "invoice_id": own_bill, "kind": "amount", "amount": "10", "auto_issue": true }),
    )
    .await;
    assert_eq!(status, 201, "{own}");
    let mine = member
        .get(&format!("{BASE}/{}", id(&own["credit_note"])))
        .await;
    assert!(
        mine.json["credit_note"]["amount"].is_null(),
        "{}",
        mine.json
    );
    assert!(
        mine.json["credit_note"]["total_amount"].is_null(),
        "{}",
        mine.json
    );
}

#[tokio::test]
async fn an_imported_credit_note_writes_a_log_and_changes_nothing_else() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let events_before = app.events().await.len();
    let note = app
        .write(move |tx| {
            let fifty = twb_core::Dec4::parse("50").expect("50");
            twb_credits::import::import_credit_note(
                tx,
                &twb_credits::import::ImportCreditNote {
                    invoice_id: invoice,
                    credit_number: "IMP-1".into(),
                    amount: fifty,
                    reason: Some("Imported".into()),
                    created_by: admin_id,
                    status: Some("issued".into()),
                    issue_date: None,
                    currency_code: "EUR".into(),
                    subtotal: fifty,
                    tax_amount: twb_core::Dec4::ZERO,
                    tax2_amount: twb_core::Dec4::ZERO,
                    total_amount: fifty,
                    tax_rate: twb_core::Dec4::ZERO,
                    tax2_rate: None,
                    tax2_compound: false,
                    vat_category: None,
                    notes: None,
                    created_at: None,
                    description: Some("Loaded from a test".into()),
                    items: vec![twb_credits::import::ImportCreditItem {
                        description: "Work".into(),
                        quantity: twb_core::Dec4::from_int(1).expect("1"),
                        unit_price: fifty,
                        total_amount: fifty,
                        tax_rate: Some(twb_core::Dec4::ZERO),
                        tax2_applies: true,
                        vat_category: None,
                        discount_percent: twb_core::Dec4::ZERO,
                        discount_amount: twb_core::Dec4::ZERO,
                        position: 0,
                        invoice_item_id: None,
                        created_at: None,
                    }],
                },
            )
        })
        .await;
    assert_eq!(note.credit_number, "IMP-1");
    assert_eq!(note.status, "issued");
    let status: String = app
        .read(move |r| {
            r.query_row(
                "SELECT status FROM invoices WHERE id = ?1",
                [invoice],
                |x| x.get::<_, String>(0),
            )
            .map_err(Into::into)
        })
        .await;
    assert_eq!(
        status, "sent",
        "an imported credit note does not cancel the bill"
    );
    let events = app.events().await;
    assert!(
        events[events_before..]
            .iter()
            .all(|(name, _)| name != "credit_note.created"),
        "import mode writes no event"
    );
    let logged: i64 = app
        .read(move |r| {
            r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'credit_note' AND change_description = 'Loaded from a test'",
                [],
                |x| x.get(0),
            )
            .map_err(Into::into)
        })
        .await;
    assert_eq!(logged, 1, "the import logs its change");
}
