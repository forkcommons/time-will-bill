//! fix27 point 4: a minus bill in a designed document uses bills' math::owed/overpaid, passing
//! the money received. A minus bill stays negative and money never paid is not named.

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

async fn minus_bill(app: &TestApp, user_id: i64, paid: i64) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        let tag = if paid == 0 { "1" } else { "2" };
        tx.execute(
            "INSERT INTO clients (name, email, address, vat_id, country, created_at, updated_at)
             VALUES (?5, ?6, '1 Example Street', 'GB123456789', 'GB', ?1, ?1)",
            params![now, 0, 0, 0, format!("Example Client {tag}"), format!("client{tag}@example.test")],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, client_address,
                 issue_date, due_date, status, subtotal, tax_rate, tax_amount, total_amount, amount_paid,
                 payment_status, currency_code, notes, terms, payment_details_text, created_by, created_at, updated_at)
             VALUES (?5, ?1, ?6, ?7, '1 Example Street',
                 '2026-03-01', '2026-03-31', 'sent', -1000000, 0, 0, -1000000, ?3,
                 'unpaid', 'EUR', 'Credit for the client', 'Payment within 30 days', 'IBAN: GB29 NWBK 6016 1331 9268 19', ?4, ?2, ?2)",
            params![client_id, now, paid, user_id, format!("INV-200{tag}"), format!("Example Client {tag}"), format!("client{tag}@example.test")],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, position, created_at)
             VALUES (?1, 'Credit line', 10000, -1000000, -1000000, 'manual', 0, ?2)",
            params![invoice_id, now],
        )?;
        Ok(invoice_id)
    })
    .await
}

async fn printed(app: &TestApp, invoice: i64) -> (String, Vec<(Option<String>, String)>) {
    app.read(move |r| {
        let collected = twb_design::doc::collect(r, invoice, "%Y-%m-%d", false)?;
        let doc = collected.doc;
        let payments: Vec<(Option<String>, String)> = doc
            .payments
            .iter()
            .map(|line| (line.label.clone(), line.amount.clone()))
            .collect();
        Ok((doc.outstanding.unwrap_or_default(), payments))
    })
    .await
}

#[tokio::test]
async fn a_design_document_keeps_a_minus_bill_negative_and_names_no_money_never_paid() {
    let app = app().await;
    let admin = app.admin().await;

    // -100 with nothing paid: outstanding stays -100, and no "paid more" line.
    let nothing = minus_bill(&app, admin.user_id, 0).await;
    let (outstanding, payments) = printed(&app, nothing).await;
    assert_eq!(outstanding, "-100.00");
    assert!(
        payments.iter().all(|(label, _)| label
            .as_deref()
            .is_none_or(|text| !text.contains("Paid more than the bill"))),
        "{payments:?}"
    );

    // -100 with 30 received: outstanding stays -100; 30 paid more than the bill, never 130.
    let partly = minus_bill(&app, admin.user_id, 300_000).await;
    let (outstanding, payments) = printed(&app, partly).await;
    assert_eq!(outstanding, "-100.00");
    assert!(
        payments.iter().any(|(label, amount)| {
            label
                .as_deref()
                .is_some_and(|text| text.contains("Paid more than the bill"))
                && amount == "30.00"
        }),
        "{payments:?}"
    );
}
