mod common;

use common::*;

#[tokio::test]
async fn payroll_export_uses_the_template_columns_and_approved_only() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (_cid, pid) =
        seed_client_project(&app, admin.user_id, "Client A", "Project A", Some(d("60"))).await;
    seed_entry(
        &app,
        admin.user_id,
        pid,
        None,
        None,
        "2026-03-02",
        "2026-03-02T09:00:00Z",
        "2026-03-02T11:00:00Z",
        7200,
        true,
        None,
        None,
        None,
        "Approved week",
        false,
    )
    .await;
    seed_entry(
        &app,
        admin.user_id,
        pid,
        None,
        None,
        "2026-03-03",
        "2026-03-03T09:00:00Z",
        "2026-03-03T10:00:00Z",
        3600,
        false,
        None,
        None,
        None,
        "Open week",
        false,
    )
    .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO timesheet_periods (user_id, period_type, period_start, period_end, status, created_at, updated_at)
             VALUES (?1, 'weekly', '2026-03-02', '2026-03-08', 'approved', ?2, ?2)",
            twb_core::rusqlite::params![admin.user_id, now],
        )?;
        Ok(())
    })
    .await;
    let day_range = "start_date=2026-03-01&end_date=2026-03-05";
    let csv = admin
        .get(&format!("/api/v1/exports/payroll?{day_range}"))
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    let text = csv.text();
    let header = text.lines().next().unwrap();
    assert_eq!(
        header,
        "user_id,username,employee_id,week_year,week_number,period_start,period_end,project_code,hours,billable_hours,non_billable_hours,rate,amount,earning_code,cost_center"
    );
    assert!(text.contains(",3,2,1,60,180,REG,"), "{text}");

    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO payroll_export_templates (name, columns, grouping, delimiter, format, is_default, is_builtin, created_at, updated_at)
             VALUES ('Day template', ?1, 'day', ';', 'csv', 1, 1, ?2, ?2)",
            twb_core::rusqlite::params![r#"["user_id","username","hours"]"#, now],
        )?;
        Ok(())
    })
    .await;
    let custom = admin
        .get(&format!("/api/v1/exports/payroll?{day_range}"))
        .await;
    assert_eq!(custom.status, 200, "{}", custom.text());
    let text = custom.text();
    let header = text.lines().next().unwrap().trim_start_matches('\u{feff}');
    assert_eq!(header, "user_id;username;hours");
    assert!(text.contains(";2"), "{text}");
    let approved = admin
        .get(&format!(
            "/api/v1/exports/payroll?{day_range}&approved_only=true"
        ))
        .await;
    assert_eq!(approved.status, 200, "{}", approved.text());
    assert!(approved.text().lines().count() >= 2, "{}", approved.text());
    assert_eq!(
        admin
            .get("/api/v1/exports/payroll?start_date=2026-03-01")
            .await
            .status,
        400
    );
    let xlsx = admin
        .get(&format!("/api/v1/exports/payroll?{day_range}&format=xlsx"))
        .await;
    assert_eq!(xlsx.status, 200);
    assert!(xlsx.body.starts_with(b"PK"));
    let own = member
        .get(&format!("/api/v1/exports/payroll?{day_range}"))
        .await;
    assert_eq!(own.status, 200);
    assert!(!own.text().contains(&admin.username));
    let header = own.text();
    let header = header.lines().next().unwrap();
    assert!(!header.contains("rate"), "{header}");
    assert!(!header.contains("amount"), "{header}");
}
