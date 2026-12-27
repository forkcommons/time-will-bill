mod common;

use common::*;
use serde_json::json;
use twb_core::Dec4;

#[tokio::test]
async fn csv_import_of_clients_makes_contacts_and_custom_fields_skips_duplicates_and_undoes() {
    let app = app().await;
    let admin = app.admin().await;
    let csv = "name,description,email,status,custom_field_erp_id,default_hourly_rate,contact_1_first_name,contact_1_last_name,contact_1_email,contact_1_is_primary\n\
Example Client,First description,hello@example.test,active,ERP-1,99.50,Alex,Example,alex@example.test,true\n\
Second Client,,second@example.test,archived,ERP-2,10,Bob,Example,bob@example.test,false\n";
    let reply = upload(
        &admin,
        "/api/v1/imports/csv/clients",
        "file",
        "clients.csv",
        "text/csv",
        csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["summary"]["successful"], 2, "{}", reply.json);
    assert_eq!(reply.json["summary"]["failed"], 0, "{}", reply.json);
    let import_id = reply.json["import_id"].as_i64().unwrap();
    assert_eq!(reply.json["record"]["status"], "completed");
    let (custom, email, rate, status, contacts, active): (
        Option<String>,
        Option<String>,
        Option<Dec4>,
        String,
        i64,
        i64,
    ) = app
        .read(move |r| {
            let (custom, email, rate, status): (Option<String>, Option<String>, Option<Dec4>, String) = r.query_row(
                "SELECT custom_fields, email, default_hourly_rate, status FROM clients WHERE name = 'Example Client'",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )?;
            let contacts: i64 = r.query_row(
                "SELECT count(*) FROM contacts WHERE client_id = (SELECT id FROM clients WHERE name = 'Example Client') AND is_primary = 1",
                [],
                |x| x.get(0),
            )?;
            let active: i64 = r.query_row(
                "SELECT count(*) FROM contacts WHERE is_active = 1",
                [],
                |x| x.get(0),
            )?;
            Ok((custom, email, rate, status, contacts, active))
        })
        .await;
    assert_eq!(custom.as_deref(), Some("{\"erp_id\":\"ERP-1\"}"));
    assert_eq!(email.as_deref(), Some("hello@example.test"));
    assert_eq!(rate, Some(d("99.5")));
    assert_eq!(status, "active");
    assert_eq!(contacts, 1);
    assert_eq!(active, 2);
    let archived: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT status FROM clients WHERE name = 'Second Client'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(
        archived, "archived",
        "the old status archived is kept as it was"
    );

    let again = upload(
        &admin,
        "/api/v1/imports/csv/clients",
        "file",
        "clients.csv",
        "text/csv",
        csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(again.status, 200, "{}", again.json);
    assert_eq!(again.json["summary"]["skipped"], 2);
    assert_eq!(again.json["summary"]["successful"], 0);

    let update_csv =
        "name,description,email\nExample Client,Changed description,changed@example.test\n";
    let updated = upload(
        &admin,
        "/api/v1/imports/csv/clients?skip_duplicates=false",
        "file",
        "clients.csv",
        "text/csv",
        update_csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    let update_id = updated.json["import_id"].as_i64().unwrap();
    let changed: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT email FROM clients WHERE name = 'Example Client'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(changed, "changed@example.test");
    let undo = admin
        .post(&format!("/api/v1/imports/{update_id}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let restored: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT email FROM clients WHERE name = 'Example Client'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(restored, "hello@example.test");

    let undo = admin
        .post(&format!("/api/v1/imports/{import_id}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    assert!(undo.json["undone_at"].is_string());
    let left: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM clients WHERE custom_fields LIKE '%ERP-1%'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, 0);
    let active_contacts: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM contacts WHERE is_active = 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(active_contacts, 0);
    assert_eq!(
        admin
            .post(&format!("/api/v1/imports/{import_id}/undo"), json!({}))
            .await
            .status,
        409
    );
    let bad = admin.post("/api/v1/imports/csv/clients", json!({})).await;
    assert_eq!(bad.status, 400);
}

#[tokio::test]
async fn wizard_inspects_guesses_columns_previews_faults_loads_and_undoes() {
    let app = app().await;
    let admin = app.admin().await;
    let csv =
        "name,email,phone\nGood Client,good@example.test,+1000000000\nBad Client,not-an-email,\n";
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "clients.csv",
        "text/csv",
        csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.status, 200, "{}", inspect.json);
    assert_eq!(inspect.json["import_type"], "clients");
    assert_eq!(inspect.json["columns"][0], "name");
    assert_eq!(inspect.json["mapping"]["name_column"], 0);
    assert_eq!(inspect.json["mapping"]["email_column"], 1);
    assert!(inspect.json["types"].as_array().unwrap().len() >= 6);
    let upload_id = inspect.json["upload_id"].as_str().unwrap().to_owned();
    let mapping = inspect.json["mapping"].clone();

    let preview = admin
        .post(
            "/api/v1/imports/wizard/preview",
            json!({"upload_id": upload_id, "import_type": "clients", "mapping": mapping}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["total"], 2);
    assert_eq!(preview.json["valid"], 1);
    assert_eq!(preview.json["invalid"], 1);
    assert_eq!(preview.json["rows"][0]["ok"], true);
    assert_eq!(preview.json["rows"][1]["ok"], false);
    assert!(
        preview.json["rows"][1]["errors"][0]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("email"),
        "{}",
        preview.json
    );
    assert_eq!(preview.json["rows"][0]["data"]["name"], "Good Client");
    assert_eq!(preview.json["upload_id"], upload_id);

    let loaded = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": upload_id, "import_type": "clients", "mapping": mapping}),
        )
        .await;
    assert_eq!(loaded.status, 200, "{}", loaded.json);
    assert_eq!(loaded.json["summary"]["successful"], 1);
    assert_eq!(loaded.json["summary"]["failed"], 1);
    assert_eq!(loaded.json["record"]["status"], "partial");
    assert!(
        !loaded.json["record"]["error_log"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let import_id = loaded.json["import_id"].as_i64().unwrap();
    let count: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM clients WHERE name = 'Good Client'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 1);
    let undo = admin
        .post(&format!("/api/v1/imports/{import_id}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let count: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM clients WHERE name = 'Good Client'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 0);
    let history = admin.get("/api/v1/imports/history").await;
    assert_eq!(history.status, 200);
    assert_eq!(history.json["imports"][0]["id"], import_id);
    assert!(history.json["imports"][0]["undone_at"].is_string());
}

#[tokio::test]
async fn wizard_imports_projects_tasks_people_hours_and_expenses_and_undoes_the_whole_load() {
    let app = app().await;
    let admin = app.admin().await;
    let (cid, _pid) = seed_client_project(
        &app,
        admin.user_id,
        "Existing Client",
        "Existing Project",
        None,
    )
    .await;
    let _ = cid;

    let projects_csv = "name,client,description,hourly_rate,status\nImported Project,Import Client,From CSV,75,active\n";
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "projects.csv",
        "text/csv",
        projects_csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.status, 200, "{}", inspect.json);
    assert_eq!(inspect.json["import_type"], "projects");
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "projects", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1);
    let project_import = load.json["import_id"].as_i64().unwrap();
    let project_count: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM projects WHERE name = 'Imported Project'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(project_count, 1);
    let undo = admin
        .post(&format!("/api/v1/imports/{project_import}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let left: i64 = app
        .read(|r| {
            let p: i64 = r.query_row(
                "SELECT count(*) FROM projects WHERE name = 'Imported Project'",
                [],
                |x| x.get(0),
            )?;
            let c: i64 = r.query_row(
                "SELECT count(*) FROM clients WHERE name = 'Import Client'",
                [],
                |x| x.get(0),
            )?;
            Ok(p + c)
        })
        .await;
    assert_eq!(left, 0);

    let tasks_csv = format!(
        "name,project,client,priority,status,due_date,estimated_hours,assignees\nImported Task,Existing Project,Existing Client,high,todo,2026-03-20,4,{}\n",
        admin.username
    );
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "tasks.csv",
        "text/csv",
        tasks_csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.json["import_type"], "tasks", "{}", inspect.json);
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "tasks", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1, "{}", load.json);
    let task_count: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM tasks WHERE name = 'Imported Task'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(task_count, 1);
    let task_import = load.json["import_id"].as_i64().unwrap();
    let undo = admin
        .post(&format!("/api/v1/imports/{task_import}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);

    let people_csv =
        "username,email,full_name,role\nimported1,imported1@example.test,Imported Person,user\n";
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "people.csv",
        "text/csv",
        people_csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.json["import_type"], "people", "{}", inspect.json);
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "people", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1, "{}", load.json);
    let user_row: Option<(String, String)> = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT username, role FROM users WHERE username = 'imported1'",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .ok())
        })
        .await;
    assert_eq!(user_row, Some(("imported1".to_owned(), "user".to_owned())));
    let people_import = load.json["import_id"].as_i64().unwrap();
    let undo = admin
        .post(&format!("/api/v1/imports/{people_import}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let people_left: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM users WHERE username = 'imported1'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(people_left, 0);

    let hours_csv = "project_name,client_name,start_time,end_time,notes,tags,billable\nExisting Project,Existing Client,2026-03-02 09:00:00,2026-03-02 10:30:00,Imported work,import,true\n";
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "hours.csv",
        "text/csv",
        hours_csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.json["import_type"], "hours", "{}", inspect.json);
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "hours", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1, "{}", load.json);
    let entries: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE notes = 'Imported work'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(entries, 1);
    let hours_import = load.json["import_id"].as_i64().unwrap();
    let undo = admin
        .post(&format!("/api/v1/imports/{hours_import}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let entries_left: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE notes = 'Imported work'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(entries_left, 0);

    let expenses_csv = "title,category,amount,currency,date,project,client,notes\nImported Expense,Travel,25.50,EUR,2026-03-03,Existing Project,Existing Client,Train\n";
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "expenses.csv",
        "text/csv",
        expenses_csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.json["import_type"], "expenses", "{}", inspect.json);
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "expenses", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1, "{}", load.json);
    let expense_count: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM expenses WHERE title = 'Imported Expense'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(expense_count, 1);
    let expenses_import = load.json["import_id"].as_i64().unwrap();
    let undo = admin
        .post(
            &format!("/api/v1/imports/{expenses_import}/undo"),
            json!({}),
        )
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let expenses_left: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM expenses WHERE title = 'Imported Expense'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(expenses_left, 0);
    let tasks_left: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM tasks WHERE name = 'Imported Task'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(tasks_left, 0);
}

#[tokio::test]
async fn csv_import_of_hours_creates_client_project_task_and_can_be_undone() {
    let app = app().await;
    let admin = app.admin().await;
    let csv = "project_name,client_name,task_name,start_time,end_time,duration_hours,notes,tags,billable\n\
New Project,New Client,New Task,2026-03-02 09:00:00,2026-03-02 10:00:00,1,First hour,one;two,true\n\
New Project,New Client,New Task,2026-03-02 11:00:00,,1.5,Second hour,,false\n";
    let reply = upload(
        &admin,
        "/api/v1/imports/csv",
        "file",
        "hours.csv",
        "text/csv",
        csv.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["summary"]["successful"], 2, "{}", reply.json);
    assert_eq!(reply.json["summary"]["failed"], 0, "{}", reply.json);
    let import_id = reply.json["import_id"].as_i64().unwrap();
    let (entries, tags, seconds, notes): (i64, String, i64, String) = app
        .read(|r| {
            let tags: String = r.query_row(
                "SELECT tags FROM time_entries WHERE notes = 'First hour'",
                [],
                |x| x.get(0),
            )?;
            let seconds: i64 = r.query_row(
                "SELECT duration_seconds FROM time_entries WHERE notes = 'Second hour'",
                [],
                |x| x.get(0),
            )?;
            let entries: i64 =
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?;
            let notes: String = r.query_row(
                "SELECT notes FROM time_entries WHERE duration_seconds = 3600",
                [],
                |x| x.get(0),
            )?;
            Ok((entries, tags, seconds, notes))
        })
        .await;
    assert_eq!(entries, 2);
    assert_eq!(tags, "one;two");
    assert_eq!(seconds, 5400);
    assert_eq!(notes, "First hour");
    // Imported hours keep the old source (`data_import.py` wrote `import`).
    let sources: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare("SELECT DISTINCT source FROM time_entries ORDER BY source")?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(sources, vec!["import".to_owned()]);
    let client: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM clients WHERE name = 'New Client'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(client, 1);
    let undo = admin
        .post(&format!("/api/v1/imports/{import_id}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let left: i64 = app
        .read(|r| {
            let entries: i64 =
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?;
            let clients: i64 = r.query_row(
                "SELECT count(*) FROM clients WHERE name = 'New Client'",
                [],
                |x| x.get(0),
            )?;
            let projects: i64 = r.query_row(
                "SELECT count(*) FROM projects WHERE name = 'New Project'",
                [],
                |x| x.get(0),
            )?;
            let tasks: i64 = r.query_row(
                "SELECT count(*) FROM tasks WHERE name = 'New Task'",
                [],
                |x| x.get(0),
            )?;
            Ok(entries + clients + projects + tasks)
        })
        .await;
    assert_eq!(left, 0);
    let bad = upload(
        &admin,
        "/api/v1/imports/csv",
        "file",
        "hours.exe",
        "text/csv",
        b"MZ",
        &[],
    )
    .await;
    assert_eq!(bad.status, 400);
}

#[tokio::test]
async fn excel_files_and_row_faults_are_read_by_the_wizard() {
    let app = app().await;
    let admin = app.admin().await;
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    sheet.write_string(0, 0, "name").unwrap();
    sheet.write_string(0, 1, "email").unwrap();
    sheet.write_string(1, 0, "Excel Client").unwrap();
    sheet.write_string(1, 1, "excel@example.test").unwrap();
    let xlsx = book.save_to_buffer().unwrap();
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "clients.xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        &xlsx,
        &[],
    )
    .await;
    assert_eq!(inspect.status, 200, "{}", inspect.json);
    assert_eq!(inspect.json["import_type"], "clients");
    assert_eq!(inspect.json["columns"], json!(["name", "email"]));
    assert_eq!(inspect.json["row_count"], 1);
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "clients", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1);

    // An Excel date cell (stored as a serial number with a date style) is read as a date.
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    for (col, header) in ["title", "category", "amount", "date"].iter().enumerate() {
        sheet.write_string(0, col as u16, *header).unwrap();
    }
    sheet.write_string(1, 0, "Excel Expense").unwrap();
    sheet.write_string(1, 1, "Travel").unwrap();
    sheet.write_number(1, 2, 12.5).unwrap();
    let date_format = rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd");
    sheet
        .write_number_with_format(1, 3, 46000.0, &date_format)
        .unwrap();
    let xlsx = book.save_to_buffer().unwrap();
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "expenses.xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        &xlsx,
        &[],
    )
    .await;
    assert_eq!(inspect.status, 200, "{}", inspect.json);
    assert_eq!(inspect.json["import_type"], "expenses", "{}", inspect.json);
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "expenses", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1, "{}", load.json);
    let date: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT expense_date FROM expenses WHERE title = 'Excel Expense'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(date, "2025-12-09");

    let csv = b"email\nsomeone@example.test\n";
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "clients.csv",
        "text/csv",
        csv,
        &[],
    )
    .await;
    let preview = admin
        .post(
            "/api/v1/imports/wizard/preview",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "clients", "mapping": {"email": 0}}),
        )
        .await;
    assert_eq!(preview.status, 400, "{}", preview.json);
    assert!(
        preview.json["error"].as_str().unwrap().contains("Name"),
        "{}",
        preview.json
    );
    let anonymous = app.anonymous();
    let denied = upload(
        &anonymous,
        "/api/v1/imports/wizard/inspect",
        "file",
        "clients.csv",
        "text/csv",
        csv,
        &[],
    )
    .await;
    assert_eq!(denied.status, 401);
    let member = app.member().await;
    let inspect = upload(
        &member,
        "/api/v1/imports/wizard/inspect",
        "file",
        "clients.csv",
        "text/csv",
        csv,
        &[],
    )
    .await;
    assert_eq!(inspect.status, 200);
    let denied = member
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "clients", "mapping": {"name": 0}}),
        )
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    let legacy = upload(
        &member,
        "/api/v1/imports/csv",
        "file",
        "hours.csv",
        "text/csv",
        csv,
        &[],
    )
    .await;
    assert_eq!(legacy.status, 403);
}

#[tokio::test]
async fn a_member_can_import_their_own_expenses_and_hours() {
    let app = app().await;
    let member = app.member().await;
    seed_client_project(&app, member.user_id, "Own Client", "Own Project", None).await;
    let hours = "project_name,client_name,start_time,end_time,notes\nOwn Project,Own Client,2026-03-02 09:00:00,2026-03-02 10:00:00,Own imported hour\n";
    let inspect = upload(
        &member,
        "/api/v1/imports/wizard/inspect",
        "file",
        "hours.csv",
        "text/csv",
        hours.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.status, 200, "{}", inspect.json);
    let load = member
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "hours", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 1, "{}", load.json);
    let expenses = "title,category,amount,date\nCoffee,Food,4.50,2026-03-02\n";
    let inspect = upload(
        &member,
        "/api/v1/imports/wizard/inspect",
        "file",
        "expenses.csv",
        "text/csv",
        expenses.as_bytes(),
        &[],
    )
    .await;
    assert_eq!(inspect.json["import_type"], "expenses", "{}", inspect.json);
    let load = member
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "expenses", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(
        load.status, 200,
        "{} || inspect={}",
        load.json, inspect.json
    );
    assert_eq!(load.json["summary"]["successful"], 1, "{}", load.json);
    let admin = app.admin().await;
    let other_hours = format!(
        "user,project_name,client_name,start_time,end_time\n{},Own Project,Own Client,2026-03-02 09:00:00,2026-03-02 10:00:00\n",
        admin.username
    );
    let inspect = upload(
        &member,
        "/api/v1/imports/wizard/inspect",
        "file",
        "hours.csv",
        "text/csv",
        other_hours.as_bytes(),
        &[],
    )
    .await;
    let preview = member
        .post(
            "/api/v1/imports/wizard/preview",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "hours", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["invalid"], 1);
    assert!(
        preview.json["rows"][0]["errors"][0]
            .as_str()
            .unwrap()
            .contains("admins"),
        "{}",
        preview.json
    );
}

#[tokio::test]
async fn templates_and_history_doors_are_open_to_the_right_people() {
    let app = app().await;
    let admin = app.admin().await;
    let template = admin.get("/api/v1/imports/templates/time-entries").await;
    assert_eq!(template.status, 200);
    let text = template.text();
    assert!(
        text.starts_with("project_name,client_name,task_name"),
        "{text}"
    );
    assert!(!text.contains("john@"));
    let clients_template = admin.get("/api/v1/imports/templates/clients").await;
    assert_eq!(clients_template.status, 200);
    let text = clients_template.text();
    assert!(
        text.starts_with("name,description,contact_person"),
        "{text}"
    );
    assert!(text.contains("custom_field_erp_id"));
    assert!(text.contains("contact_1_first_name"));
    assert!(!text.contains("example.com"), "{text}");
    assert_eq!(
        app.anonymous().get("/api/v1/exports/history").await.status,
        401
    );
    assert_eq!(
        app.anonymous().get("/api/v1/imports/history").await.status,
        401
    );
    assert_eq!(admin.get("/api/v1/imports/99999").await.status, 404);
    assert_eq!(admin.get("/api/v1/exports/99999").await.status, 404);
    assert_eq!(
        admin
            .post("/api/v1/imports/99999/undo", json!({}))
            .await
            .status,
        404
    );
}
