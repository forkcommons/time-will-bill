//! Bank statements and matching, through the real doors.

use twb_core::Dec4;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/bank";

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_bills::area(),
        twb_payments::area(),
        twb_stock::area(),
        twb_bank::area(),
    ])
    .await
}

async fn seed_invoice(
    app: &TestApp,
    created_by: i64,
    number: &str,
    status: &str,
    total: &str,
    payment_status: &str,
) -> i64 {
    let number = number.to_owned();
    let status = status.to_owned();
    let total = Dec4::parse(total).unwrap();
    let payment_status = payment_status.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at)
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')
             ON CONFLICT(id) DO NOTHING",
            [],
        )?;
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, issue_date, due_date, status,
                 total_amount, currency_code, payment_status, amount_paid, created_by, created_at, updated_at)
             VALUES (?1, 1, 'Acme', '2026-03-01', '2026-03-31', ?2, ?3, 'EUR', ?4, 0, ?5,
                     '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            params![number, status, total, payment_status, created_by],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn import(
    who: &Client,
    name: &str,
    bytes: Vec<u8>,
    account: Option<&str>,
) -> twb_core::testing::Reply {
    let mut body = Vec::new();
    let boundary = "----twbbankboundary";
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"statement\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&bytes);
    body.extend_from_slice(b"\r\n");
    if let Some(label) = account {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"account_label\"\r\n\r\n{label}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    who.send(
        twb_core::axum::http::Method::POST,
        &format!("{BASE}/import"),
        &format!("multipart/form-data; boundary={boundary}"),
        body,
    )
    .await
}

async fn import_csv(app: &TestApp, admin: &Client, account: Option<&str>) -> Vec<i64> {
    let csv = b"date,amount,reference,counterparty,currency\n2026-03-04,100.00,INV-100,Acme,EUR\n2026-03-03,40.00,no match,Other,USD\n";
    let reply = import(admin, "statement.csv", csv.to_vec(), account).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["imported"], 2);
    let _ = app;
    reply.json["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn a_csv_statement_is_imported_and_listed_newest_first() {
    let app = app().await;
    let admin = app.admin().await;
    let ids = import_csv(&app, &admin, Some("Operating")).await;
    let queue = admin.get(&format!("{BASE}/transactions")).await;
    assert_eq!(queue.status, 200, "{}", queue.json);
    assert_eq!(queue.json["total"], 2);
    let rows = queue.json["transactions"].as_array().unwrap();
    assert_eq!(rows[0]["id"], ids[0]);
    assert_eq!(rows[0]["booking_date"], "2026-03-04");
    assert_eq!(rows[0]["amount"], json!(100));
    assert_eq!(rows[0]["currency"], "EUR");
    assert_eq!(rows[0]["account_label"], "Operating");
    assert_eq!(rows[0]["counterparty"], "Acme");
    assert_eq!(rows[0]["reference"], "INV-100");
    assert_eq!(rows[0]["match_status"], "pending");
    assert_eq!(rows[1]["booking_date"], "2026-03-03");
    // An empty status lists everything.
    let all = admin.get(&format!("{BASE}/transactions?status=")).await;
    assert_eq!(all.json["total"], 2);
}

#[tokio::test]
async fn a_camt053_statement_is_imported_with_debit_and_credit() {
    let app = app().await;
    let admin = app.admin().await;
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.02">
  <BkToCstmrStmt><Stmt>
    <Ntry>
      <Amt Ccy="EUR">250.00</Amt>
      <CdtDbtInd>CRDT</CdtDbtInd>
      <BookgDt><Dt>2026-03-02</Dt></BookgDt>
      <NtryDtls><TxDtls><Refs><EndToEndId>INV-200</EndToEndId></Refs>
        <RltdPties><Dbtr><Nm>Bolt</Nm></Dbtr></RltdPties>
      </TxDtls></NtryDtls>
    </Ntry>
    <Ntry>
      <Amt Ccy="EUR">12.50</Amt>
      <CdtDbtInd>DBIT</CdtDbtInd>
      <ValDt><Dt>2026-03-01</Dt></ValDt>
    </Ntry>
  </Stmt></BkToCstmrStmt>
</Document>"#;
    let reply = import(&admin, "statement.xml", xml.as_bytes().to_vec(), None).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["imported"], 2);
    let txs = reply.json["transactions"].as_array().unwrap();
    let credit = txs.iter().find(|t| t["amount"] == json!(250)).unwrap();
    assert_eq!(credit["reference"], "INV-200");
    assert_eq!(credit["counterparty"], "Bolt");
    let debit = txs.iter().find(|t| t["amount"] == json!(-12.5)).unwrap();
    assert_eq!(debit["booking_date"], "2026-03-01");
}

#[tokio::test]
async fn bad_or_empty_statements_are_refused_or_reported() {
    let app = app().await;
    let admin = app.admin().await;
    let bad = import(&admin, "bad.xml", b"<Document><Ntry>".to_vec(), None).await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(
        bad.json["error"]
            .as_str()
            .unwrap()
            .contains("Invalid CAMT.053 XML")
    );

    let empty = import(
        &admin,
        "empty.csv",
        b"date,amount\nnot a date,10\n".to_vec(),
        None,
    )
    .await;
    assert_eq!(empty.status, 200, "{}", empty.json);
    assert_eq!(empty.json["imported"], 0);
    assert_eq!(empty.json["message"], "No transactions found in file");

    let no_file = admin
        .post(
            &format!("{BASE}/import"),
            json!({"statement": "not a file"}),
        )
        .await;
    assert_eq!(no_file.status, 400, "{}", no_file.json);
}

#[tokio::test]
async fn pending_lines_carry_scored_suggestions() {
    let app = app().await;
    let admin = app.admin().await;
    let matching = seed_invoice(&app, admin.user_id, "INV-100", "sent", "100", "unpaid").await;
    let close = seed_invoice(&app, admin.user_id, "INV-101", "sent", "100.05", "unpaid").await;
    let _far = seed_invoice(&app, admin.user_id, "INV-999", "sent", "200", "unpaid").await;
    let _ = import_csv(&app, &admin, None).await;
    let queue = admin.get(&format!("{BASE}/transactions")).await;
    let rows = queue.json["transactions"].as_array().unwrap();
    let first = rows.iter().find(|t| t["reference"] == "INV-100").unwrap();
    let suggestions = first["suggestions"].as_array().unwrap();
    assert_eq!(suggestions.len(), 2);
    assert_eq!(suggestions[0]["invoice_id"], matching);
    assert_eq!(suggestions[0]["score"], json!(7));
    assert_eq!(suggestions[1]["invoice_id"], close);
    assert_eq!(suggestions[1]["invoice_number"], "INV-101");
    assert_eq!(suggestions[1]["score"], json!(1.95));
    // A line with no amount near an open bill has no suggestion.
    let second = rows.iter().find(|t| t["reference"] == "no match").unwrap();
    assert_eq!(second["suggestions"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn confirming_a_match_records_the_payment_and_marks_the_bill_paid() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = seed_invoice(&app, admin.user_id, "INV-100", "sent", "100", "unpaid").await;
    let ids = import_csv(&app, &admin, None).await;
    let txn = ids[0];

    let reply = admin
        .post(
            &format!("{BASE}/transactions/{txn}/confirm"),
            json!({"invoice_id": invoice}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["message"], "Matched");
    assert_eq!(reply.json["transaction"]["match_status"], "matched");
    assert_eq!(reply.json["transaction"]["matched_invoice_id"], invoice);
    let payment = &reply.json["payment"];
    assert_eq!(payment["invoice_id"], invoice);
    assert_eq!(payment["amount"], json!(100));
    assert_eq!(payment["method"], "bank_transfer");
    assert_eq!(payment["status"], "completed");
    assert_eq!(payment["payment_date"], "2026-03-04");
    assert_eq!(payment["received_by"], admin.user_id);
    assert!(payment["id"].as_i64().is_some());
    assert_eq!(
        reply.json["transaction"]["matched_payment_id"],
        payment["id"]
    );

    let stored: (String, String, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status, payment_status, amount_paid FROM invoices WHERE id = ?1",
                [invoice],
                |x| Ok((x.get(0)?, x.get(1)?, x.get::<_, Dec4>(2)?.raw())),
            )?)
        })
        .await;
    assert_eq!(stored.0, "paid");
    assert_eq!(stored.1, "fully_paid");
    assert_eq!(stored.2, Dec4::parse("100").unwrap().raw());

    // Second confirm: the line is no longer pending.
    let again = admin
        .post(
            &format!("{BASE}/transactions/{txn}/confirm"),
            json!({"invoice_id": invoice}),
        )
        .await;
    assert_eq!(again.status, 409, "{}", again.json);
    assert_eq!(again.json["error_code"], "not_pending");
    assert_eq!(again.json["error"], "Transaction is not pending");

    // A matched line cannot be ignored.
    let ignore = admin
        .post(&format!("{BASE}/transactions/{txn}/ignore"), json!({}))
        .await;
    assert_eq!(ignore.status, 409, "{}", ignore.json);
    assert_eq!(ignore.json["error_code"], "already_matched");
}

#[tokio::test]
async fn a_partial_payment_leaves_the_bill_open_and_a_draft_is_numbered_and_paid() {
    let app = app().await;
    let admin = app.admin().await;
    let partial = seed_invoice(&app, admin.user_id, "INV-200", "sent", "100", "unpaid").await;
    let draft = seed_invoice(&app, admin.user_id, "INV-300", "draft", "40", "unpaid").await;
    let ids = import_csv(&app, &admin, None).await;
    // First line is 100.00: a partial payment on the 100 bill needs a smaller amount.
    let csv = b"date,amount,reference\n2026-03-04,40.00,part\n";
    let reply = import(&admin, "part.csv", csv.to_vec(), None).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let small = reply.json["transactions"][0]["id"].as_i64().unwrap();

    let confirm = admin
        .post(
            &format!("{BASE}/transactions/{small}/confirm"),
            json!({"invoice_id": partial}),
        )
        .await;
    assert_eq!(confirm.status, 200, "{}", confirm.json);
    let state: (String, String, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status, payment_status, amount_paid FROM invoices WHERE id = ?1",
                [partial],
                |x| Ok((x.get(0)?, x.get(1)?, x.get::<_, Dec4>(2)?.raw())),
            )?)
        })
        .await;
    assert_eq!(state.0, "sent");
    assert_eq!(state.1, "partially_paid");
    assert_eq!(state.2, Dec4::parse("40").unwrap().raw());

    // The 100 line pays a draft of 40 in full: it leaves draft, gets a number and is paid.
    let confirm = admin
        .post(
            &format!("{BASE}/transactions/{}/confirm", ids[0]),
            json!({"invoice_id": draft}),
        )
        .await;
    assert_eq!(confirm.status, 200, "{}", confirm.json);
    let state: (String, String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status, payment_status, invoice_number FROM invoices WHERE id = ?1",
                [draft],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(state.0, "paid");
    assert_eq!(state.1, "overpaid");
    assert_eq!(state.2, "INV-300");
    assert!(!state.2.is_empty());
}

#[tokio::test]
async fn a_cancelled_bill_or_missing_bill_is_refused() {
    let app = app().await;
    let admin = app.admin().await;
    let cancelled =
        seed_invoice(&app, admin.user_id, "INV-400", "cancelled", "100", "unpaid").await;
    let ids = import_csv(&app, &admin, None).await;
    let txn = ids[0];
    let reply = admin
        .post(
            &format!("{BASE}/transactions/{txn}/confirm"),
            json!({"invoice_id": cancelled}),
        )
        .await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert_eq!(reply.json["error_code"], "invoice_cancelled");
    let missing = admin
        .post(
            &format!("{BASE}/transactions/{txn}/confirm"),
            json!({"invoice_id": 9999}),
        )
        .await;
    assert_eq!(missing.status, 404, "{}", missing.json);
    assert_eq!(missing.json["error_code"], "invalid_invoice");
    let no_id = admin
        .post(&format!("{BASE}/transactions/{txn}/confirm"), json!({}))
        .await;
    assert_eq!(no_id.status, 400, "{}", no_id.json);
}

#[tokio::test]
async fn ignore_marks_a_line_and_keeps_matched_lines() {
    let app = app().await;
    let admin = app.admin().await;
    let ids = import_csv(&app, &admin, None).await;
    let txn = ids[1];
    let reply = admin
        .post(&format!("{BASE}/transactions/{txn}/ignore"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["message"], "Ignored");
    assert_eq!(reply.json["transaction"]["match_status"], "ignored");
    let ignored = admin
        .get(&format!("{BASE}/transactions?status=ignored"))
        .await;
    assert_eq!(ignored.json["total"], 1);
    let pending = admin.get(&format!("{BASE}/transactions")).await;
    assert_eq!(pending.json["total"], 1);
    let missing = admin
        .post(&format!("{BASE}/transactions/9999/ignore"), json!({}))
        .await;
    assert_eq!(missing.status, 404, "{}", missing.json);
    assert_eq!(missing.json["error_code"], "not_found");
}

#[tokio::test]
async fn only_an_admin_may_use_the_bank_doors() {
    let app = app().await;
    let member = app.member().await;
    let manager = app.manager().await;
    for who in [&member, &manager] {
        let list = who.get(&format!("{BASE}/transactions")).await;
        assert_eq!(list.status, 403, "{}", list.json);
        let confirm = who
            .post(
                &format!("{BASE}/transactions/1/confirm"),
                json!({"invoice_id": 1}),
            )
            .await;
        assert_eq!(confirm.status, 403, "{}", confirm.json);
    }
    let nobody = app.anonymous().get(&format!("{BASE}/transactions")).await;
    assert_eq!(nobody.status, 401, "{}", nobody.json);
}

#[tokio::test]
async fn an_imported_line_is_logged() {
    let app = app().await;
    let admin = app.admin().await;
    let ids = import_csv(&app, &admin, None).await;
    let logged: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'bank_transaction' AND entity_id = ?1 AND action = 'created'",
                [ids[0]],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(logged, 1);
    let value: Value = admin.get(&format!("{BASE}/transactions")).await.json;
    assert_eq!(value["transactions"].as_array().unwrap().len(), 2);
}
