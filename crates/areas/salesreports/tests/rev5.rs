//! Rules from review rev5: the mapping initial can be changed on edit, an empty field name and
//! zero custom field leave entries unassigned, and the mailed report shows its date range.

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_salesreports::area()]).await
}

const MAPPINGS: &str = "/api/salesman-email-mappings";
const UNPAID: &str = "/api/unpaid-hours/by-salesman";
const GENERATE: &str = "/api/salesman-reports/generate";

async fn seed(app: &TestApp, ann_id: i64, fields: &str) {
    let fields = fields.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, custom_fields, created_at, updated_at) VALUES ('Client A', ?1, ?2, ?2)",
            params![fields, now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, created_at, updated_at) VALUES ('Project A1', ?1, ?2, ?2)",
            params![client, now],
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds, billable, paid, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, 1, 0, ?3, ?3)",
            params![ann_id, project, now],
        )?;
        Ok(())
    })
    .await;
}

/// #32: the edit dialog's Salesman Initial is saved by PUT (and stays unique).
#[tokio::test]
async fn rev5_mapping_initial_can_be_changed() {
    let app = app().await;
    let admin = app.admin().await;
    let made = admin
        .post(
            MAPPINGS,
            json!({"salesman_initial": "MM", "email_address": "mm@example.test"}),
        )
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    let id = made.json["mapping"]["id"].as_i64().unwrap();
    admin
        .post(
            MAPPINGS,
            json!({"salesman_initial": "PB", "email_address": "pb@example.test"}),
        )
        .await;
    let changed = admin
        .put(
            &format!("{MAPPINGS}/{id}"),
            json!({"salesman_initial": " mz ", "email_address": "mm@example.test"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["mapping"]["salesman_initial"], "MZ");
    let taken = admin
        .put(
            &format!("{MAPPINGS}/{id}"),
            json!({"salesman_initial": "PB"}),
        )
        .await;
    assert_eq!(taken.status, 400, "{}", taken.json);
    assert_eq!(
        taken.json["fields"]["salesman_initial"],
        "Mapping for this initial already exists"
    );
}

/// #46: an empty field name matches no field, and a numeric zero is unassigned, as in Python.
#[tokio::test]
async fn rev5_empty_field_name_and_zero_value_are_unassigned() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    seed(&app, ann.user_id, r#"{"salesman":0}"#).await;
    let reply = admin.get(&format!("{UNPAID}?salesman_field_name=")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let data = reply.json["data"].as_object().unwrap();
    assert_eq!(data.len(), 1, "{:?}", data.keys().collect::<Vec<_>>());
    assert_eq!(data["_UNASSIGNED_"]["total_entries"], 1, "{}", reply.json);
    // With the default field name, the numeric zero is still unassigned, not a group "0".
    let reply = admin.get(UNPAID).await;
    let data = reply.json["data"].as_object().unwrap();
    assert_eq!(data.len(), 1, "{:?}", data.keys().collect::<Vec<_>>());
    assert_eq!(data["_UNASSIGNED_"]["total_entries"], 1, "{}", reply.json);
}

/// #46: the mailed report shows the selected date range in its HTML, as the old template did.
#[tokio::test]
async fn rev5_mailed_report_shows_the_date_range() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    seed(&app, ann.user_id, r#"{"salesman":"MM"}"#).await;
    admin
        .post(
            MAPPINGS,
            json!({"salesman_initial": "MM", "email_address": "mm@example.test"}),
        )
        .await;
    let reply = admin
        .post(
            GENERATE,
            json!({"start_date": "2026-03-01", "end_date": "2026-03-31", "send_emails": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    let html = mails[0].html.as_deref().unwrap_or("");
    assert!(
        html.contains("2026-03-01 to 2026-03-31"),
        "the mail lost the date range: {html}"
    );
}
