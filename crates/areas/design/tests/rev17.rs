//! Review rev17 proof for fix25 (design document): a minus bill stays negative and only money
//! actually paid over the bill is named. Uncommitted: shows the fault as it is.

use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_design::area(),
    ])
    .await
}

async fn bill(app: &TestApp, user_id: i64, total_raw: i64, paid_raw: i64, number: &str) -> i64 {
    let number = number.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        let name = format!("Client {number}");
        let email = format!("{number}@example.test");
        let vat = format!("GB{number}");
        tx.execute(
            "INSERT INTO clients (name, email, address, vat_id, country, created_at, updated_at)
             VALUES (?1, ?2, '1 Example Street', ?3, 'GB', ?4, ?4)",
            params![name, email, vat, now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, client_address,
                 issue_date, due_date, status, subtotal, tax_rate, tax_amount, total_amount, amount_paid,
                 payment_status, currency_code, notes, terms, payment_details_text, created_by, created_at, updated_at)
             VALUES (?1, ?2, 'Example Client', 'client@example.test', '1 Example Street',
                 '2026-03-01', '2026-03-31', 'sent', ?4, 0, 0, ?4, ?5,
                 'unpaid', 'EUR', 'Thank you', 'Payment within 30 days', 'IBAN: GB29 NWBK 6016 1331 9268 19', ?3, ?6, ?6)",
            params![number, client_id, user_id, total_raw, paid_raw, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, position, created_at)
             VALUES (?1, 'Correction line', 10000, ?2, ?2, 'other', 0, ?3)",
            params![invoice_id, total_raw, now],
        )?;
        Ok(invoice_id)
    })
    .await
}

async fn design_lines(app: &TestApp, invoice: i64) -> (String, Vec<(Option<String>, String)>) {
    app.read(move |r| {
        let collected = twb_design::doc::collect(r, invoice, "%Y-%m-%d", false)?;
        let doc = collected.doc;
        let payments: Vec<(Option<String>, String)> = doc
            .payments
            .iter()
            .map(|line| (line.label.clone(), line.amount.clone()))
            .collect();
        Ok((doc.outstanding.clone().unwrap_or_default(), payments))
    })
    .await
}

#[tokio::test]
async fn finding4_design_document_shows_a_minus_bill_as_paid_more_than_the_bill() {
    let app = app().await;
    let admin = app.admin().await;

    // A minus bill of -100.00 with nothing paid: the office owes the client 100.00.
    let minus = bill(&app, admin.user_id, -1_000_000, 0, "INV-2001").await;
    let (outstanding, payments) = design_lines(&app, minus).await;
    assert_eq!(
        outstanding, "0.00",
        "BUG: a minus bill must stay negative (-100.00): {payments:?}"
    );
    assert!(
        payments.iter().any(|(label, amount)| {
            label
                .as_deref()
                .is_some_and(|text| text.contains("Paid more than the bill"))
                && amount == "100.00"
        }),
        "BUG: printed 'Paid more than the bill: 100.00' with nothing paid: {payments:?}"
    );

    // A minus bill of -100.00 with 30.00 paid: the minus bill stays -100.00 and only the 30.00
    // paid is over the bill.
    let minus_paid = bill(&app, admin.user_id, -1_000_000, 300_000, "INV-2002").await;
    let (outstanding, payments) = design_lines(&app, minus_paid).await;
    assert_eq!(
        outstanding, "0.00",
        "BUG: the minus bill must stay -100.00: {payments:?}"
    );
    assert!(
        payments.iter().any(|(label, amount)| {
            label
                .as_deref()
                .is_some_and(|text| text.contains("Paid more than the bill"))
                && amount == "130.00"
        }),
        "BUG: printed 130.00 as paid more than the bill instead of 30.00: {payments:?}"
    );
}
