mod common;

use common::*;
use serde_json::json;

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

#[tokio::test]
async fn labor_compliance_exports_presets_weekly_hours_and_belgium_attendance() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (_cid, pid) = seed_client_project(&app, admin.user_id, "Client A", "Project A", None).await;
    seed_entry(
        &app,
        member.user_id,
        pid,
        None,
        None,
        "2026-03-02",
        "2026-03-02T09:00:00Z",
        "2026-03-02T19:00:00Z",
        10 * 3600,
        true,
        None,
        None,
        None,
        "Long day",
        false,
    )
    .await;
    seed_entry(
        &app,
        member.user_id,
        pid,
        None,
        None,
        "2026-03-03",
        "2026-03-03T09:00:00Z",
        "2026-03-03T18:00:00Z",
        9 * 3600,
        true,
        None,
        None,
        None,
        "Second day",
        false,
    )
    .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO daily_attendance_records (user_id, work_date, status, total_work_seconds, total_break_seconds, locked_at, created_at, updated_at)
             VALUES (?1, '2026-03-02', 'present', 28800, 1800, ?2, ?2, ?2)",
            twb_core::rusqlite::params![member.user_id, now],
        )?;
        let day_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO attendance_work_periods (attendance_day_id, user_id, start_time, end_time, duration_seconds, source, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-02T08:00:00Z', '2026-03-02T16:30:00Z', 28800, 'manual', ?3, ?3)",
            twb_core::rusqlite::params![day_id, member.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO attendance_breaks (attendance_day_id, user_id, start_time, end_time, duration_seconds, break_type, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-02T12:00:00Z', '2026-03-02T12:30:00Z', 1800, 'rest', ?3, ?3)",
            twb_core::rusqlite::params![day_id, member.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO attendance_corrections (attendance_day_id, entity_type, entity_id, corrected_values, reason, requested_by, created_at, updated_at)
             VALUES (?1, 'period', 1, '{}', 'Forgot to clock out', ?2, ?3, ?3)",
            twb_core::rusqlite::params![day_id, member.user_id, now],
        )?;
        Ok(())
    })
    .await;
    let presets = admin.get("/api/v1/reports/labor-compliance").await;
    assert_eq!(presets.status, 200, "{}", presets.json);
    assert_eq!(presets.json["presets"].as_array().unwrap().len(), 3);
    assert_eq!(presets.json["presets"][0]["id"], "belgium-attendance");
    let range = "start_date=2026-03-01&end_date=2026-03-05";
    let eu = admin
        .get(&format!("/api/v1/reports/labor-compliance/eu-wtd?{range}"))
        .await;
    assert_eq!(eu.status, 200, "{}", eu.json);
    assert_eq!(eu.json["count"], 1);
    assert_eq!(eu.json["meta"]["weekly_threshold"], json!(48));
    assert_eq!(eu.json["rows"][0]["total_hours"], json!(19));
    assert_eq!(eu.json["rows"][0]["overtime_hours"], json!(0));
    assert_eq!(eu.json["rows"][0]["over_limit"], "no");
    let us = admin
        .get(&format!(
            "/api/v1/reports/labor-compliance/us-flsa?{range}&weekly_threshold=15"
        ))
        .await;
    assert_eq!(us.status, 200, "{}", us.json);
    assert_eq!(us.json["rows"][0]["overtime_hours"], json!(4));
    assert_eq!(us.json["rows"][0]["earning_code"], "OT");
    let over = admin
        .get(&format!("/api/v1/reports/labor-compliance/us-flsa?{range}&weekly_threshold=15&overages_only=true"))
        .await;
    assert_eq!(over.json["count"], 1);
    let csv = admin
        .get(&format!(
            "/api/v1/reports/labor-compliance/us-flsa?{range}&weekly_threshold=15&format=csv"
        ))
        .await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    assert!(
        text.starts_with("user_id,username,display_name,week_year"),
        "{text}"
    );
    assert!(text.contains("OT"), "{text}");
    let empty_range = admin
        .get("/api/v1/reports/labor-compliance/eu-wtd?start_date=2025-01-01&end_date=2025-01-05&format=csv")
        .await;
    assert!(empty_range.text().contains("No records in range"));
    assert_eq!(
        admin
            .get(&format!("/api/v1/reports/labor-compliance/nope?{range}"))
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .get("/api/v1/reports/labor-compliance/eu-wtd")
            .await
            .status,
        400
    );
    let denied = member
        .get(&format!(
            "/api/v1/reports/labor-compliance/eu-wtd?{range}&user_id={}",
            admin.user_id
        ))
        .await;
    assert_eq!(denied.status, 403);

    let belgium = admin
        .get(&format!(
            "/api/v1/reports/labor-compliance/belgium-attendance?{range}"
        ))
        .await;
    assert_eq!(belgium.status, 200, "{}", belgium.json);
    assert_eq!(belgium.json["count"], 1);
    let row = &belgium.json["rows"][0];
    assert_eq!(row["work_date"], "2026-03-02");
    assert_eq!(row["net_work_hours"], json!(8));
    assert_eq!(row["break_hours"], json!(0.5));
    assert_eq!(row["locked"], "yes");
    assert_eq!(row["correction_count"], 1);
    assert_eq!(row["last_correction_reason"], "Forgot to clock out");
    assert_eq!(row["royal_decree_config_version"], "pending-2026");
    assert!(row["work_period_starts"].as_str().unwrap().contains('T'));
}

#[tokio::test]
async fn audit_events_csv_is_for_approvers_and_shows_time_events() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let member = app.member().await;
    let (_cid, pid) = seed_client_project(&app, admin.user_id, "Client A", "Project A", None).await;
    seed_entry(
        &app,
        member.user_id,
        pid,
        None,
        None,
        "2026-03-02",
        "2026-03-02T09:00:00Z",
        "2026-03-02T10:00:00Z",
        3600,
        true,
        None,
        None,
        None,
        "Audited hour",
        false,
    )
    .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO audit_logs (user_id, entity_type, entity_id, entity_name, action, change_description, created_at)
             VALUES (?1, 'time_entry', 99, 'Time entry', 'created', 'Made a time entry', ?2)",
            twb_core::rusqlite::params![manager.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO audit_logs (user_id, entity_type, entity_id, entity_name, action, change_description, created_at)
             VALUES (?1, 'client', 99, 'Client', 'created', 'Made a client', ?2)",
            twb_core::rusqlite::params![admin.user_id, now],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        member.get("/api/v1/reports/audit-events.csv").await.status,
        403
    );
    app.write(move |tx| {
        twb_approvals::store::update_policy(
            tx,
            twb_approvals::store::PolicyChange {
                approver_user_ids: Some(vec![manager.user_id]),
                ..Default::default()
            },
        )?;
        Ok(())
    })
    .await;
    let csv = manager
        .get("/api/v1/reports/audit-events.csv?start_date=2026-03-01&end_date=2026-03-05")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    let text = csv.text();
    assert!(text.starts_with(
        "id,created_at,user_id,action,entity_type,entity_id,entity_name,change_description,reason"
    ));
    assert!(text.contains("time_entry"), "{text}");
    assert!(!text.contains("Made a client"), "{text}");
    let admin_csv = admin
        .get("/api/v1/reports/audit-events.csv?start_date=2026-03-01&end_date=2026-03-05")
        .await;
    assert!(admin_csv.text().contains("Made a time entry"));
    assert!(!admin_csv.text().contains("Made a client"));
}
