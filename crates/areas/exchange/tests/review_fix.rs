mod common;

use common::*;
use serde_json::json;

#[tokio::test]
async fn a_member_without_see_prices_gets_no_rate_or_amount_in_the_payroll_export() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (_cid, pid) = seed_client_project(
        &app,
        admin.user_id,
        "Review Client",
        "Review Project",
        Some(d("60")),
    )
    .await;
    seed_entry(
        &app,
        member.user_id,
        pid,
        None,
        None,
        "2026-03-02",
        "2026-03-02T09:00:00Z",
        "2026-03-02T11:00:00Z",
        7200,
        true,
        Some(d("60")),
        None,
        None,
        "work",
        false,
    )
    .await;
    let range = "start_date=2026-03-01&end_date=2026-03-05";
    let own = member
        .get(&format!("/api/v1/exports/payroll?{range}"))
        .await;
    assert_eq!(own.status, 200, "{}", own.text());
    let text = own.text();
    let header = text.lines().next().unwrap();
    assert!(!header.contains("rate"), "{header}");
    assert!(!header.contains("amount"), "{header}");
    assert!(!text.contains(",60,120,"), "{text}");

    let admin_csv = admin.get(&format!("/api/v1/exports/payroll?{range}")).await;
    assert_eq!(admin_csv.status, 200, "{}", admin_csv.text());
    let text = admin_csv.text();
    assert!(text.contains("rate,amount"), "{text}");
    assert!(text.contains(",60,120,REG,"), "{text}");

    let own_xlsx = member
        .get(&format!("/api/v1/exports/payroll?{range}&format=xlsx"))
        .await;
    assert_eq!(own_xlsx.status, 200);
}

#[tokio::test]
async fn wizard_hours_import_does_not_create_clients_or_projects_without_their_permissions() {
    let app = app().await;
    let member = app.with_permissions(&["create_time_entries"]).await;
    let csv = "project_name,client_name,start_time,end_time,notes\nReview Made Project,Review Made Client,2026-03-02 09:00:00,2026-03-02 10:00:00,work\n";
    let inspect = upload(
        &member,
        "/api/v1/imports/wizard/inspect",
        "file",
        "hours.csv",
        "text/csv",
        csv.as_bytes(),
        &[("import_type", "hours")],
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
    assert_eq!(load.json["summary"]["successful"], 0, "{}", load.json);
    assert_eq!(load.json["summary"]["failed"], 1, "{}", load.json);
    let (clients, projects, entries): (i64, i64, i64) = app
        .read(|r| {
            Ok((
                r.query_row("SELECT count(*) FROM clients", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM projects", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!((clients, projects, entries), (0, 0, 0));
}

#[tokio::test]
async fn a_member_cannot_import_an_expense_onto_a_hidden_clients_project() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (_cid, _pid) =
        seed_client_project(&app, admin.user_id, "Hidden Client", "Hidden Project", None).await;
    let csv = "title,category,amount,project_name,client_name\nSneaky,travel,10,Hidden Project,Hidden Client\n";
    let inspect = upload(
        &member,
        "/api/v1/imports/wizard/inspect",
        "file",
        "expenses.csv",
        "text/csv",
        csv.as_bytes(),
        &[("import_type", "expenses")],
    )
    .await;
    assert_eq!(inspect.status, 200, "{}", inspect.json);
    let preview = member
        .post(
            "/api/v1/imports/wizard/preview",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "expenses", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["valid"], 0, "{}", preview.json);
    assert_eq!(preview.json["invalid"], 1, "{}", preview.json);
    let load = member
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "expenses", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    assert_eq!(load.json["summary"]["successful"], 0, "{}", load.json);
    assert_eq!(load.json["summary"]["failed"], 1, "{}", load.json);
    let stored: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM expenses", [], |x| x.get(0))?))
        .await;
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn every_load_emits_one_import_completed_event_with_its_own_type() {
    let app = app().await;
    let admin = app.admin().await;
    let csv = "project_name,client_name,start_time,end_time,notes\nEvent Project,Event Client,2026-03-02 09:00:00,2026-03-02 10:00:00,work\n";
    let inspect = upload(
        &admin,
        "/api/v1/imports/wizard/inspect",
        "file",
        "hours.csv",
        "text/csv",
        csv.as_bytes(),
        &[("import_type", "hours")],
    )
    .await;
    assert_eq!(inspect.status, 200, "{}", inspect.json);
    let load = admin
        .post(
            "/api/v1/imports/wizard/load",
            json!({"upload_id": inspect.json["upload_id"], "import_type": "hours", "mapping": inspect.json["mapping"]}),
        )
        .await;
    assert_eq!(load.status, 200, "{}", load.json);
    let events = app.events().await;
    let kinds: Vec<String> = events
        .iter()
        .filter(|(name, _)| name == "import.completed")
        .map(|(_, payload)| payload["import_type"].as_str().unwrap_or("").to_owned())
        .collect();
    assert_eq!(kinds, vec!["hours".to_owned()]);
}
