mod common;

use common::*;
use serde_json::{Value, json};
use twb_core::User;

#[tokio::test]
async fn an_export_is_recorded_expires_after_seven_days_and_can_be_downloaded() {
    let app = app().await;
    let admin = app.admin().await;
    let other = app.manager().await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_at, updated_at) VALUES ('Client A', ?1, ?1)",
            [now],
        )?;
        let cid = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, created_at, updated_at) VALUES ('Project A', ?1, ?2, ?2)",
            twb_core::rusqlite::params![cid, now],
        )?;
        let pid = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                 duration_seconds, notes, source, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, '2026-03-02', '2026-03-02T09:00:00Z', '2026-03-02T10:00:00Z', 3600,
                 'First pass', 'manual', 1, ?4, ?4)",
            twb_core::rusqlite::params![admin.user_id, pid, cid, now],
        )?;
        tx.execute(
            "INSERT INTO activities (user_id, action, entity_type, entity_id, description, created_at)
             VALUES (?1, 'created', 'time_entry', 1, 'First pass', ?2)",
            twb_core::rusqlite::params![admin.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO calendar_events (user_id, title, start_time, end_time, created_at, updated_at)
             VALUES (?1, 'Planning', '2026-03-02T12:00:00Z', '2026-03-02T13:00:00Z', ?2, ?2)",
            twb_core::rusqlite::params![admin.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO comments (content, user_id, created_at, updated_at) VALUES ('A comment', ?1, ?2, ?2)",
            twb_core::rusqlite::params![admin.user_id, now],
        )?;
        Ok(())
    })
    .await;
    let created = admin
        .post("/api/v1/exports/gdpr", json!({"format": "json"}))
        .await;
    assert_eq!(created.status, 200, "{}", created.json);
    assert_eq!(created.json["success"], true);
    let id = created.json["export_id"].as_i64().unwrap();
    assert!(
        created.json["download_url"]
            .as_str()
            .unwrap()
            .contains("download")
    );
    assert!(
        created.json["filename"]
            .as_str()
            .unwrap()
            .ends_with(".json")
    );

    let history = admin.get("/api/v1/exports/history").await;
    assert_eq!(history.status, 200, "{}", history.json);
    assert_eq!(history.json["exports"][0]["id"], id);
    assert_eq!(history.json["exports"][0]["status"], "completed");
    assert_eq!(history.json["exports"][0]["is_expired"], false);
    assert!(history.json["exports"][0]["expires_at"].is_string());
    assert_eq!(history.json["items"][0]["id"], id);

    let status = admin.get(&format!("/api/v1/exports/{id}")).await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert!(status.json["record_count"].as_i64().unwrap() > 0);

    assert_eq!(
        other.get(&format!("/api/v1/exports/{id}")).await.status,
        404
    );
    assert_eq!(
        other
            .get(&format!("/api/v1/exports/{id}/download"))
            .await
            .status,
        404
    );

    let download = admin.get(&format!("/api/v1/exports/{id}/download")).await;
    assert_eq!(download.status, 200);
    let data: Value = serde_json::from_slice(&download.body).unwrap();
    assert_eq!(data["export_info"]["export_type"], "GDPR Full Data Export");
    assert_eq!(data["user_profile"]["id"], admin.user_id);
    assert_eq!(data["time_entries"].as_array().unwrap().len(), 1);
    assert_eq!(data["time_entries"][0]["project"], "Project A");
    assert_eq!(data["projects"].as_array().unwrap().len(), 1);
    assert_eq!(data["projects"][0]["name"], "Project A");
    assert!(!data["activities"].as_array().unwrap().is_empty());
    assert_eq!(data["calendar_events"].as_array().unwrap().len(), 1);
    assert_eq!(data["comments"].as_array().unwrap().len(), 1);

    app.set_now("2026-03-12T10:00:00Z");
    let expired = admin.get(&format!("/api/v1/exports/{id}/download")).await;
    assert_eq!(expired.status, 410, "{}", expired.json);
    let history = admin.get("/api/v1/exports/history").await;
    assert_eq!(history.json["exports"][0]["is_expired"], true);
}

#[tokio::test]
async fn a_full_data_export_in_zip_has_csv_files_and_keeps_prices_from_people_without_them() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (cid, pid) =
        seed_client_project(&app, admin.user_id, "Client A", "Project A", Some(d("50"))).await;
    seed_entry(
        &app,
        member.user_id,
        pid,
        Some(cid),
        None,
        "2026-03-02",
        "2026-03-02T09:00:00Z",
        "2026-03-02T10:00:00Z",
        3600,
        true,
        Some(d("50")),
        Some(d("30")),
        Some("work"),
        "Own hour",
        false,
    )
    .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO expenses (user_id, project_id, client_id, title, category, amount, currency_code,
                 expense_date, status, billable, reimbursable, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'Train ticket', 'Travel', ?4, 'EUR', '2026-03-02', 'pending', 0, 1, ?5, ?5)",
            twb_core::rusqlite::params![member.user_id, pid, cid, d("42.50"), now],
        )?;
        tx.execute(
            "INSERT INTO weekly_time_goals (user_id, target_hours, week_start_date, week_end_date, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-02', '2026-03-08', ?3, ?3)",
            twb_core::rusqlite::params![member.user_id, d("40"), now],
        )?;
        Ok(())
    })
    .await;
    let created = member
        .post("/api/v1/exports/gdpr", json!({"format": "zip"}))
        .await;
    assert_eq!(created.status, 200, "{}", created.json);
    let id = created.json["export_id"].as_i64().unwrap();
    // A saved export is checked against the rights at download, also for its owner.
    let download = member.get(&format!("/api/v1/exports/{id}/download")).await;
    assert_eq!(download.status, 403, "{}", download.json);
    // The masked content of the export the person owns.
    let (data, body) = app
        .read(move |r| {
            let user = User::load(r, member.user_id)?.expect("member");
            let (data, lists) = twb_exchange::exports::gdpr_data(r, &user, r.office_zone()?)?;
            let body = twb_exchange::exports::gdpr_bytes(&data, &lists, "zip", "export", ',')?;
            Ok((data, body))
        })
        .await;
    let names: Vec<String> = {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&body)).unwrap();
        (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().to_owned())
            .collect()
    };
    assert!(names.iter().any(|n| n.ends_with(".json")), "{names:?}");
    assert!(names.contains(&"time_entries.csv".to_owned()), "{names:?}");
    assert!(names.contains(&"expenses.csv".to_owned()), "{names:?}");
    assert_eq!(data["projects"][0]["hourly_rate"], Value::Null);
    assert_eq!(data["expenses"][0]["amount"], Value::Null);
    assert_eq!(data["weekly_goals"][0]["target_hours"], json!(40));
    assert_eq!(data["user_profile"]["username"], member.username);
}

#[tokio::test]
async fn filtered_export_keeps_to_the_filters_and_format() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.with_permissions(&["see_prices", "see_costs"]).await;
    let (_cid, pid) = seed_client_project(&app, admin.user_id, "Client A", "Project A", None).await;
    seed_entry(
        &app,
        admin.user_id,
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
        Some("admin"),
        "Admin hour",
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
        "2026-03-03T11:00:00Z",
        7200,
        false,
        None,
        None,
        Some("member"),
        "Member hour",
        false,
    )
    .await;
    let created = member
        .post(
            "/api/v1/exports/filtered",
            json!({"format": "json", "filters": {"include_time_entries": true, "include_projects": true}}),
        )
        .await;
    assert_eq!(created.status, 200, "{}", created.json);
    let id = created.json["export_id"].as_i64().unwrap();
    let download = member.get(&format!("/api/v1/exports/{id}/download")).await;
    let data: Value = serde_json::from_slice(&download.body).unwrap();
    assert_eq!(data["time_entries"].as_array().unwrap().len(), 1);
    assert_eq!(data["time_entries"][0]["notes"], "Member hour");
    assert!(data.get("projects").is_none());

    let body = admin
        .post(
            "/api/v1/exports/filtered",
            json!({"format": "csv", "filters": {"include_time_entries": true, "project_id": pid, "billable_only": true}}),
        )
        .await;
    assert_eq!(body.status, 200, "{}", body.json);
    let id = body.json["export_id"].as_i64().unwrap();
    let download = admin.get(&format!("/api/v1/exports/{id}/download")).await;
    assert_eq!(download.status, 200);
    let text = download.text();
    assert!(text.contains("Admin hour"), "{text}");
    assert!(!text.contains("Member hour"), "{text}");
    assert_eq!(
        admin
            .post("/api/v1/exports/filtered", json!({"format": "xml"}))
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .post("/api/v1/exports/gdpr", json!({"format": "xml"}))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn detailed_time_export_has_the_old_columns_email_and_hidden_prices() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (cid, pid) =
        seed_client_project(&app, admin.user_id, "Client A", "Project A", Some(d("120"))).await;
    seed_entry(
        &app,
        member.user_id,
        pid,
        Some(cid),
        None,
        "2026-03-02",
        "2026-03-02T09:00:00Z",
        "2026-03-02T10:30:00Z",
        5400,
        true,
        Some(d("120")),
        Some(d("45")),
        Some("dev,urgent"),
        "Build the thing",
        false,
    )
    .await;
    let path = "/api/v1/exports/time-entries?format=csv&start_date=2026-03-01&end_date=2026-03-05";
    let all = admin.get(path).await;
    assert_eq!(all.status, 200, "{}", all.text());
    let text = all.text();
    let header = text.lines().next().unwrap().trim_start_matches('\u{feff}');
    for column in [
        "ID",
        "Date",
        "Email",
        "User",
        "Project",
        "Client",
        "Task",
        "Start Time",
        "End Time",
        "Duration (hours)",
        "Duration (formatted)",
        "Billed",
        "Notes",
        "Tags",
        "Source",
        "Billable",
        "Billable Rate",
        "Cost Rate",
        "Created At",
        "Updated At",
    ] {
        assert!(header.contains(column), "missing {column} in {header}");
    }
    assert!(
        text.contains(&format!("{}@example.test", member.username)),
        "{text}"
    );
    assert!(text.contains("120"), "{text}");
    assert!(text.contains("45"), "{text}");
    assert!(text.contains("01:30:00"), "{text}");
    assert!(text.contains("1.5"), "{text}");

    let own = member.get(path).await;
    assert_eq!(own.status, 200, "{}", own.text());
    let text = own.text();
    let header = text.lines().next().unwrap();
    assert!(header.contains("Email"), "{header}");
    assert!(!header.contains("Billable Rate"), "{header}");
    assert!(!header.contains("Cost Rate"), "{header}");
    assert!(!text.contains("120"), "{text}");
    assert!(!text.contains("45"), "{text}");

    let xlsx = admin.get(&path.replace("format=csv", "format=excel")).await;
    assert_eq!(xlsx.status, 200);
    assert!(xlsx.body.starts_with(b"PK"));
    let xlsx_text = xlsx_all_text(&xlsx.body);
    assert!(
        xlsx_text.contains("Billable Rate"),
        "workbook should have the price column"
    );
    let own_xlsx = member
        .get(&path.replace("format=csv", "format=excel"))
        .await;
    assert!(own_xlsx.body.starts_with(b"PK"));
    let own_text = xlsx_all_text(&own_xlsx.body);
    assert!(!own_text.contains("Billable Rate"));
    assert!(!own_text.contains("Cost Rate"));

    let chosen = admin
        .get("/api/v1/exports/time-entries?columns=date,email,duration_hours")
        .await;
    assert_eq!(chosen.status, 200);
    let header = chosen.text();
    let header = header
        .lines()
        .next()
        .unwrap()
        .trim_start_matches('\u{feff}');
    assert_eq!(header, "Date,Email,Duration (hours)");

    let filtered = admin
        .get("/api/v1/exports/time-entries?start_date=2026-03-01&end_date=2026-03-05&billable=yes&source=manual&tags=urgent")
        .await;
    assert!(filtered.text().contains("Build the thing"));
    let none = admin
        .get("/api/v1/exports/time-entries?start_date=2026-03-01&end_date=2026-03-05&billable=no")
        .await;
    assert!(!none.text().contains("Build the thing"));
    let by_client = admin
        .get(&format!("/api/v1/exports/time-entries?client_id={cid}"))
        .await;
    assert!(by_client.text().contains("Build the thing"));
    let by_user = admin
        .get(&format!(
            "/api/v1/exports/time-entries?user_id={}",
            member.user_id
        ))
        .await;
    assert!(by_user.text().contains("Build the thing"));

    assert_eq!(
        admin
            .get("/api/v1/exports/time-entries?start_date=nope")
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .get("/api/v1/exports/time-entries?format=pdf")
            .await
            .status,
        400
    );
    assert_eq!(
        member
            .get(&format!(
                "/api/v1/exports/time-entries?user_id={}",
                admin.user_id
            ))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn project_user_task_unpaid_profit_and_summary_exports_work_and_respect_scope() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (cid, pid) =
        seed_client_project(&app, admin.user_id, "Client A", "Project A", Some(d("100"))).await;
    let (_, pid2) =
        seed_client_project(&app, admin.user_id, "Client B", "Project B", Some(d("80"))).await;
    let task_id: i64 = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, created_by, created_at, updated_at)
                 VALUES (?1, 'Task A', 'done', ?2, ?3, ?3)",
                twb_core::rusqlite::params![pid, admin.user_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    seed_entry(
        &app,
        admin.user_id,
        pid,
        Some(cid),
        Some(task_id),
        "2026-03-02",
        "2026-03-02T09:00:00Z",
        "2026-03-02T11:00:00Z",
        7200,
        true,
        Some(d("100")),
        Some(d("40")),
        None,
        "Admin work",
        false,
    )
    .await;
    seed_entry(
        &app,
        member.user_id,
        pid2,
        Some(cid),
        None,
        "2026-03-03",
        "2026-03-03T09:00:00Z",
        "2026-03-03T10:00:00Z",
        3600,
        true,
        Some(d("80")),
        None,
        None,
        "Member work",
        false,
    )
    .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO expenses (user_id, project_id, client_id, title, category, amount, tax_amount, currency_code,
                 expense_date, status, billable, reimbursable, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'Materials', 'Materials', ?4, 0, 'EUR', '2026-03-02', 'approved', 1, 1, ?5, ?5)",
            twb_core::rusqlite::params![admin.user_id, pid, cid, d("20"), now],
        )?;
        tx.execute(
            "INSERT INTO project_costs (project_id, user_id, description, category, amount, currency_code,
                 billable, cost_date, created_at, updated_at)
             VALUES (?1, ?2, 'Hosting', 'Software', ?3, 'EUR', 1, '2026-03-02', ?4, ?4)",
            twb_core::rusqlite::params![pid, admin.user_id, d("10"), now],
        )?;
        tx.execute(
            "INSERT INTO invoices (invoice_number, project_id, client_name, client_id, issue_date, due_date,
                 status, subtotal, total_amount, currency_code, created_by, created_at, updated_at)
             VALUES ('INV-1', ?1, 'Client A', ?2, '2026-03-01', '2026-03-30', 'sent', ?3, ?3, 'EUR', ?4, ?5, ?5)",
            twb_core::rusqlite::params![pid, cid, d("200"), admin.user_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO payments (invoice_id, amount, currency, payment_date, status, created_at, updated_at)
             VALUES (?1, ?2, 'EUR', '2026-03-03', 'completed', ?3, ?3)",
            twb_core::rusqlite::params![invoice_id, d("150"), now],
        )?;
        Ok(())
    })
    .await;
    let range = "start_date=2026-03-01&end_date=2026-03-05";
    for (path, magic) in [
        ("/api/v1/exports/projects-report", b"PK".as_slice()),
        ("/api/v1/exports/users-report", b"PK".as_slice()),
        ("/api/v1/exports/tasks-report", b"PK".as_slice()),
        ("/api/v1/exports/unpaid-hours", b"PK".as_slice()),
        ("/api/v1/exports/profit", b"PK".as_slice()),
        ("/api/v1/exports/summary.pdf", b"%PDF".as_slice()),
    ] {
        let url = format!("{path}?{range}");
        let reply = admin.get(&url).await;
        assert_eq!(reply.status, 200, "{url}: {}", reply.text());
        assert!(
            reply.body.starts_with(magic),
            "{url} has the wrong file type"
        );
    }
    let projects = admin
        .get(&format!("/api/v1/exports/projects-report?{range}"))
        .await;
    let text = xlsx_all_text(&projects.body);
    assert!(text.contains("Project Report"), "{text}");
    assert!(text.contains("Project A"));
    let profit = admin.get(&format!("/api/v1/exports/profit?{range}")).await;
    let text = xlsx_all_text(&profit.body);
    assert!(text.contains("Profit Report"), "{text}");
    assert_eq!(
        member
            .get(&format!("/api/v1/exports/profit?{range}"))
            .await
            .status,
        403
    );
    let own = member
        .get(&format!("/api/v1/exports/projects-report?{range}"))
        .await;
    assert_eq!(own.status, 200);
    let own_text = xlsx_all_text(&own.body);
    assert!(!own_text.contains("Hourly Rate"), "{own_text}");
    assert!(!own_text.contains("Total Costs"), "{own_text}");
    assert_eq!(
        member
            .get(&format!(
                "/api/v1/exports/users-report?{range}&user_id={}",
                admin.user_id
            ))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn export_and_import_rules_record_states() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (eid, iid, iid2) = app
        .write(move |tx| {
            let user = User::load(tx, admin_id)?
                .ok_or_else(|| twb_core::Error::internal("admin missing"))?;
            let eid = twb_exchange::history::create_export(tx, &user, "gdpr", "json", None)?;
            twb_exchange::history::start_export(tx, eid)?;
            twb_exchange::history::fail_export(tx, eid, "Boom")?;
            let iid = twb_exchange::history::create_import(tx, &user, "csv", Some("rows.csv"))?;
            twb_exchange::history::start_import(tx, iid)?;
            twb_exchange::history::add_import_error(tx, iid, "Bad row", Some(&json!({"row": 1})))?;
            twb_exchange::history::progress_import(tx, iid, 2, 1, 1)?;
            twb_exchange::history::set_import_summary(tx, iid, &json!({"ok": 1}))?;
            twb_exchange::history::partial_complete_import(tx, iid)?;
            let iid2 = twb_exchange::history::create_import(tx, &user, "csv", None)?;
            twb_exchange::history::fail_import(tx, iid2, Some("All bad"))?;
            Ok((eid, iid, iid2))
        })
        .await;
    let failed = admin.get(&format!("/api/v1/exports/{eid}")).await;
    assert_eq!(failed.status, 200, "{}", failed.json);
    assert_eq!(failed.json["status"], "failed");
    assert_eq!(failed.json["error_message"], "Boom");
    let partial = admin.get(&format!("/api/v1/imports/{iid}")).await;
    assert_eq!(partial.status, 200, "{}", partial.json);
    assert_eq!(partial.json["status"], "partial");
    assert_eq!(partial.json["total_records"], 2);
    assert_eq!(partial.json["successful_records"], 1);
    assert_eq!(partial.json["failed_records"], 1);
    assert_eq!(partial.json["error_log"][0]["error"], "Bad row");
    assert_eq!(partial.json["import_summary"]["ok"], 1);
    let all_bad = admin.get(&format!("/api/v1/imports/{iid2}")).await;
    assert_eq!(all_bad.json["status"], "failed");
    assert_eq!(all_bad.json["error_log"][0]["error"], "All bad");
}
