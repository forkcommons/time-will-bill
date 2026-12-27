//! fix20: saved exports are checked at download (also for their owner), the GDPR export masks
//! money by the right, and the payroll export follows the one rate rule.

mod common;

use common::*;
use serde_json::json;
use twb_core::User;
use twb_core::rusqlite::params;

#[tokio::test]
async fn a_saved_export_is_checked_against_the_rights_of_its_owner_at_download() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let owned = admin
        .post(
            "/api/v1/exports/filtered",
            json!({"format": "json", "filters": {"include_time_entries": true}}),
        )
        .await;
    assert_eq!(owned.status, 200, "{}", owned.json);
    let id = owned.json["export_id"].as_i64().unwrap();
    assert_eq!(
        admin
            .get(&format!("/api/v1/exports/{id}/download"))
            .await
            .status,
        200
    );

    // The owner loses see_prices after the export was made.
    app.write(|tx| {
        tx.execute(
            "DELETE FROM role_permissions
             WHERE role_id = (SELECT id FROM roles WHERE name = 'admin')
               AND permission_id = (SELECT id FROM permissions WHERE name = 'see_prices')",
            [],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        admin
            .get(&format!("/api/v1/exports/{id}/download"))
            .await
            .status,
        403
    );

    // An owner without the rights never downloads their own saved export.
    let mine = member
        .post(
            "/api/v1/exports/filtered",
            json!({"format": "json", "filters": {"include_time_entries": true}}),
        )
        .await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    let member_export = mine.json["export_id"].as_i64().unwrap();
    assert_eq!(
        member
            .get(&format!("/api/v1/exports/{member_export}/download"))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn the_gdpr_export_masks_invoice_amounts_and_project_costs_by_the_right() {
    let app = app().await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let (cid, pid) = seed_client_project(&app, uid, "Acme", "Web", Some(d("100"))).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, issue_date, due_date,
                 subtotal, total_amount, created_by, created_at, updated_at)
             VALUES ('INV-1', ?1, 'Acme', '2026-03-01', '2026-04-01', 43210000, 43210000, ?2, ?3, ?3)",
            params![cid, uid, now],
        )?;
        tx.execute(
            "INSERT INTO project_costs (project_id, user_id, description, category, amount,
                 currency_code, billable, invoiced, cost_date, created_at, updated_at)
             VALUES (?1, ?2, 'Host', 'office', 12340000, 'EUR', 1, 0, '2026-03-01', ?3, ?3)",
            params![pid, uid, now],
        )?;
        Ok(())
    })
    .await;
    app.write(|tx| {
        for name in ["see_prices", "see_costs"] {
            tx.execute(
                "DELETE FROM role_permissions
                 WHERE role_id = (SELECT id FROM roles WHERE name = 'admin')
                   AND permission_id = (SELECT id FROM permissions WHERE name = ?1)",
                [name],
            )?;
        }
        Ok(())
    })
    .await;
    let (data, _lists) = app
        .read(move |r| {
            let user = User::load(r, uid)?.expect("admin");
            twb_exchange::exports::gdpr_data(r, &user, r.office_zone()?)
        })
        .await;
    assert_eq!(data["invoices"][0]["total_amount"], serde_json::Value::Null);
    assert_eq!(data["invoices"][0]["subtotal"], serde_json::Value::Null);
    assert_eq!(data["project_costs"][0]["amount"], serde_json::Value::Null);
    assert!(!data.to_string().contains("4321"));
    assert!(!data.to_string().contains("1234"));
}

#[tokio::test]
async fn the_payroll_export_uses_the_entry_rate_without_rounding_it_first() {
    let app = app().await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let (_cid, pid) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at)
                 VALUES ('Acme', 'active', ?1, ?1)",
                params![now],
            )?;
            let cid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, hourly_rate, created_at, updated_at)
                 VALUES ('Web', ?1, 'active', 1, 333333, ?2, ?2)",
                params![cid, now],
            )?;
            let pid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                   duration_seconds, billable, billable_rate, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-02-10', '2026-02-10T08:00:00Z', '2026-02-10T11:00:00Z',
                   10800, 1, 500000, 'work', ?4, ?4)",
                params![uid, pid, cid, now],
            )?;
            Ok((cid, pid))
        })
        .await;
    let csv = admin
        .get("/api/v1/exports/payroll?start_date=2026-02-10&end_date=2026-02-10&format=csv")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    let text = csv.text();
    assert!(text.contains(",50,150,REG,"), "{text}");
    let billable = app
        .read(move |r| twb_prices::money::project_billable_money(r, pid, false))
        .await;
    assert_eq!(billable, d("150"));
}
