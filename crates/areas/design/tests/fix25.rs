//! fix25: a bill design never prints a negative amount to pay; the excess is named (rule C,
//! review rev15 finding 7).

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

async fn overpaid_bill(app: &TestApp, user_id: i64) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, email, address, vat_id, country, created_at, updated_at)
             VALUES ('Example Client', 'client@example.test', '1 Example Street', 'GB123456789', 'GB', ?1, ?1)",
            [now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, client_email, client_address,
                 issue_date, due_date, status, subtotal, tax_rate, tax_amount, total_amount, amount_paid,
                 payment_status, currency_code, notes, terms, payment_details_text, created_by, created_at, updated_at)
             VALUES ('INV-1001', ?1, 'Example Client', 'client@example.test', '1 Example Street',
                 '2026-03-01', '2026-03-31', 'paid', 1000000, 0, 0, 1000000, 1200000,
                 'overpaid', 'EUR', 'Thank you', 'Payment within 30 days', 'IBAN: GB29 NWBK 6016 1331 9268 19', ?3, ?2, ?2)",
            params![client_id, now, user_id],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, position, created_at)
             VALUES (?1, 'Design work', 10000, 1000000, 1000000, 'time', 0, ?2)",
            params![invoice_id, now],
        )?;
        Ok(invoice_id)
    })
    .await
}

#[tokio::test]
async fn a_design_prints_zero_to_pay_and_names_the_excess() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = overpaid_bill(&app, admin.user_id).await;
    let (outstanding, balance_due, payments) = app
        .read(move |r| {
            let collected = twb_design::doc::collect(r, invoice, "%Y-%m-%d", false)?;
            let doc = collected.doc;
            let balance_due = doc
                .balance_due
                .as_ref()
                .map(|line| line.amount.clone())
                .unwrap_or_default();
            let payments: Vec<(Option<String>, String)> = doc
                .payments
                .iter()
                .map(|line| (line.label.clone(), line.amount.clone()))
                .collect();
            Ok((
                doc.outstanding.clone().unwrap_or_default(),
                balance_due,
                payments,
            ))
        })
        .await;
    assert_eq!(outstanding, "0.00");
    assert_eq!(balance_due, "0.00");
    assert!(
        payments.iter().any(|(label, amount)| {
            label
                .as_deref()
                .is_some_and(|text| text.contains("Paid more than the bill"))
                && amount == "20.00"
        }),
        "{payments:?}"
    );
}
