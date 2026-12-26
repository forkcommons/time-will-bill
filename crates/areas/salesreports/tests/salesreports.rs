use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(vec![twb_salesreports::area()]).await
}

const MAPPINGS: &str = "/api/salesman-email-mappings";
const UNPAID: &str = "/api/unpaid-hours/by-salesman";
const PREVIEW: &str = "/api/salesman-reports/preview-email";
const GENERATE: &str = "/api/salesman-reports/generate";

async fn mapping(who: &Client, body: Value) -> Value {
    let reply = who.post(MAPPINGS, body).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    reply.json["mapping"].clone()
}

/// Clients, projects, invoices and time entries for the unpaid hours:
/// MM on Client A (1.5 h + 2 h directly), PB on Client B (1 h, plus excluded rows),
/// unassigned on Client C and Client D.
async fn seed_unpaid(app: &TestApp, ann_id: i64) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        let client = |name: &str, fields: Option<&str>| -> twb_core::Result<i64> {
            tx.execute(
                "INSERT INTO clients (name, custom_fields, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
                params![name, fields, now],
            )?;
            Ok(tx.last_insert_rowid())
        };
        let client_a = client("Client A", Some(r#"{"salesman":"mm"}"#))?;
        let client_b = client("Client B", Some(r#"{"salesman":" pb "}"#))?;
        let client_c = client("Client C", Some(r#"{"salesman":""}"#))?;
        let client_d = client("Client D", None)?;
        let project = |name: &str, client_id: i64, fixed_fee: i64| -> twb_core::Result<i64> {
            tx.execute(
                "INSERT INTO projects (name, client_id, is_fixed_fee, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![name, client_id, fixed_fee, now],
            )?;
            Ok(tx.last_insert_rowid())
        };
        let project_a = project("Project A1", client_a, 0)?;
        let project_b = project("Project B1", client_b, 0)?;
        let project_fixed = project("Fixed fee", client_a, 1)?;
        let project_c = project("Project C1", client_c, 0)?;
        let project_d = project("Project D1", client_d, 0)?;
        let entry = |work_date: &str, project_id: Option<i64>, client_id: Option<i64>, end: Option<&str>, seconds: Option<i64>, billable: i64, paid: i64, notes: Option<&str>| -> twb_core::Result<i64> {
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time, duration_seconds, billable, paid, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
                params![
                    ann_id,
                    project_id,
                    client_id,
                    work_date,
                    format!("{work_date}T08:00:00Z"),
                    end.map(|e| format!("{work_date}T{e}")),
                    seconds,
                    billable,
                    paid,
                    notes,
                    now,
                ],
            )?;
            Ok(tx.last_insert_rowid())
        };
        // Counted for MM: 1 h + 0.5 h on Project A1, 2 h directly on Client A.
        entry("2026-03-02", Some(project_a), None, Some("09:00:00Z"), Some(3600), 1, 0, Some("work one"))?;
        entry("2026-03-03", Some(project_a), None, Some("09:30:00Z"), Some(1800), 1, 0, None)?;
        entry("2026-03-04", None, Some(client_a), Some("10:00:00Z"), Some(7200), 1, 0, None)?;
        // Not counted: not billable, running, paid, on an invoice, fixed fee.
        entry("2026-03-02", Some(project_b), None, Some("09:00:00Z"), Some(3600), 0, 0, None)?;
        entry("2026-03-02", Some(project_b), None, None, Some(3600), 1, 0, None)?;
        entry("2026-03-02", Some(project_b), None, Some("09:00:00Z"), Some(3600), 1, 1, None)?;
        let invoiced = entry("2026-03-02", Some(project_b), None, Some("09:00:00Z"), Some(3600), 1, 0, None)?;
        entry("2026-03-02", Some(project_fixed), None, Some("09:00:00Z"), Some(3600), 1, 0, None)?;
        // Counted for PB: the link to the invoice was released.
        let released = entry("2026-03-02", Some(project_b), None, Some("09:00:00Z"), Some(3600), 1, 0, None)?;
        // Unassigned.
        entry("2026-03-02", Some(project_c), None, Some("09:00:00Z"), Some(3600), 1, 0, None)?;
        entry("2026-03-02", Some(project_d), None, Some("09:00:00Z"), Some(3600), 1, 0, None)?;

        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, created_by, created_at, updated_at)
             VALUES ('INV-1', 'Client B', ?1, '2026-03-03', '2026-03-17', ?2, ?3, ?3)",
            params![client_b, ann_id, now],
        )?;
        let invoice = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at)
             VALUES (?1, ?2, 10000, ?3)",
            params![invoiced, invoice, now],
        )?;
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at, released_at, released_reason)
             VALUES (?1, ?2, 10000, ?3, ?3, 'redo')",
            params![released, invoice, now],
        )?;
        Ok(invoice)
    })
    .await
}

#[tokio::test]
async fn mappings_are_listed_created_changed_and_deleted_by_an_admin_only() {
    let app = app().await;
    let (ann, admin) = (app.member().await, app.admin().await);
    assert_eq!(app.anonymous().get(MAPPINGS).await.status, 401);
    assert_eq!(ann.get(MAPPINGS).await.status, 403);
    assert_eq!(
        ann.post(MAPPINGS, json!({"salesman_initial": "MM"}))
            .await
            .status,
        403
    );

    let mm = mapping(
        &admin,
        json!({"salesman_initial": " mm ", "email_pattern": "{value}@example.test", "notes": "  main man  "}),
    )
    .await;
    let id = mm["id"].as_i64().unwrap();
    assert_eq!(mm["salesman_initial"], "MM");
    assert_eq!(mm["email_pattern"], "{value}@example.test");
    assert_eq!(mm["notes"], "main man");
    assert_eq!(mm["resolved_email"], "MM@example.test");
    assert_eq!(mm["is_active"], true);
    assert!(mm["email_address"].is_null());
    assert!(mm["domain"].is_null());

    let duplicate = admin
        .post(
            MAPPINGS,
            json!({"salesman_initial": "mm", "domain": "other.test"}),
        )
        .await;
    assert_eq!(duplicate.status, 400, "{}", duplicate.json);
    assert_eq!(duplicate.json["code"], "validation_error");
    assert_eq!(
        duplicate.json["fields"]["salesman_initial"],
        "Mapping for this initial already exists"
    );
    let missing = admin
        .post(MAPPINGS, json!({"email_address": "x@example.test"}))
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(
        missing.json["fields"]["salesman_initial"],
        "Salesman initial is required"
    );

    mapping(
        &admin,
        json!({"salesman_initial": "PB", "email_address": "pb@example.test"}),
    )
    .await;
    mapping(
        &admin,
        json!({"salesman_initial": "KL", "domain": "example.test"}),
    )
    .await;
    let zz = mapping(
        &admin,
        json!({"salesman_initial": "ZZ", "domain": "example.test", "is_active": false}),
    )
    .await;
    assert_eq!(zz["resolved_email"], "ZZ@example.test");
    assert_eq!(zz["is_active"], false);

    let list = admin.get(MAPPINGS).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["success"], true);
    let initials: Vec<&str> = list.json["mappings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["salesman_initial"].as_str().unwrap())
        .collect();
    assert_eq!(initials, ["KL", "MM", "PB", "ZZ"]);
    let (active, email_zz, email_pb): (Vec<String>, Option<String>, Option<String>) = app
        .read(|r| {
            Ok((
                twb_salesreports::store::all_active(r)?
                    .into_iter()
                    .map(|m| m.salesman_initial)
                    .collect(),
                twb_salesreports::store::email_for_initial(r, "zz")?,
                twb_salesreports::store::email_for_initial(r, " pb ")?,
            ))
        })
        .await;
    assert_eq!(active, ["KL", "MM", "PB"]);
    assert_eq!(email_zz, None);
    assert_eq!(email_pb.as_deref(), Some("pb@example.test"));

    // Change the email way; absent fields stay, null clears.
    let changed = admin
        .put(
            &format!("{MAPPINGS}/{id}"),
            json!({"email_address": "mm@direct.test"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["message"], "Mapping updated successfully");
    assert_eq!(changed.json["mapping"]["resolved_email"], "mm@direct.test");
    assert_eq!(
        changed.json["mapping"]["email_pattern"],
        "{value}@example.test"
    );
    let changed = admin
        .put(
            &format!("{MAPPINGS}/{id}"),
            json!({"email_address": null, "email_pattern": null, "domain": "new.test", "is_active": false}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["mapping"]["email_address"], Value::Null);
    assert_eq!(changed.json["mapping"]["resolved_email"], "MM@new.test");
    assert_eq!(changed.json["mapping"]["is_active"], false);
    assert_eq!(
        admin
            .put(&format!("{MAPPINGS}/9999"), json!({"notes": "x"}))
            .await
            .status,
        404
    );

    let deleted = admin.delete(&format!("{MAPPINGS}/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["success"], true);
    assert_eq!(deleted.json["message"], "Mapping deleted successfully");
    assert_eq!(admin.delete(&format!("{MAPPINGS}/{id}")).await.status, 404);
    let after = admin.get(MAPPINGS).await;
    assert_eq!(after.json["mappings"].as_array().unwrap().len(), 3);

    // Every change is in the audit log.
    let actions: Vec<String> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'salesman_email_mapping' AND entity_id = ?1 ORDER BY id",
            )?;
            Ok(q.query_map([id], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(actions, ["created", "updated", "updated", "deleted"]);
}

#[tokio::test]
async fn the_email_of_an_initial_is_previewed() {
    let app = app().await;
    let admin = app.admin().await;
    // No mapping yet: the pattern or the domain is used.
    let reply = admin
        .post(
            PREVIEW,
            json!({"salesman_initial": " qq ", "email_pattern": "{value}@preview.test"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json,
        json!({"success": true, "email": "QQ@preview.test", "salesman_initial": "QQ"})
    );
    let reply = admin
        .post(
            PREVIEW,
            json!({"salesman_initial": "qq", "domain": "preview.test"}),
        )
        .await;
    assert_eq!(reply.json["email"], "QQ@preview.test");
    let reply = admin.post(PREVIEW, json!({"salesman_initial": "qq"})).await;
    assert_eq!(reply.json["email"], Value::Null);
    // A mapping wins over what is given.
    mapping(
        &admin,
        json!({"salesman_initial": "QQ", "email_address": "qq@mapped.test"}),
    )
    .await;
    let reply = admin
        .post(
            PREVIEW,
            json!({"salesman_initial": "qq", "email_pattern": "{value}@ignored.test"}),
        )
        .await;
    assert_eq!(reply.json["email"], "qq@mapped.test");
    let bad = admin.post(PREVIEW, json!({"domain": "x.test"})).await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert_eq!(
        bad.json["fields"]["salesman_initial"],
        "Salesman initial is required"
    );
}

#[tokio::test]
async fn unpaid_hours_are_grouped_by_the_salesman_field_of_the_client() {
    let app = app().await;
    let (ann, admin) = (app.member().await, app.admin().await);
    seed_unpaid(&app, ann.user_id).await;
    assert_eq!(ann.get(UNPAID).await.status, 403);
    assert_eq!(ann.post(GENERATE, json!({})).await.status, 403);

    let groups = app
        .read(|r| twb_salesreports::store::group_by_salesman(r, None, None, "salesman"))
        .await;
    let keys: Vec<&str> = groups.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(keys, ["MM", "PB", "_UNASSIGNED_"]);
    assert_eq!(groups[0].1.len(), 3);

    let reply = admin.get(UNPAID).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let data = &reply.json["data"];
    let keys: Vec<&str> = data
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["MM", "PB", "_UNASSIGNED_"]);

    let mm = &data["MM"];
    assert_eq!(mm["total_hours"], 3.5);
    assert_eq!(mm["total_entries"], 3);
    assert_eq!(mm["clients"], json!(["Client A"]));
    assert_eq!(mm["projects"], json!(["Project A1"]));
    let entries = mm["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["date"], "2026-03-02");
    assert_eq!(entries[0]["project"], "Project A1");
    assert_eq!(entries[0]["client"], "Client A");
    assert_eq!(entries[0]["user"], ann.username);
    assert_eq!(entries[0]["duration"], 1);
    assert_eq!(entries[0]["notes"], "work one");
    assert_eq!(entries[1]["duration"], 0.5);
    assert_eq!(entries[1]["notes"], "");
    assert_eq!(entries[2]["date"], "2026-03-04");
    assert_eq!(entries[2]["project"], "");
    assert_eq!(entries[2]["client"], "Client A");
    assert_eq!(entries[2]["duration"], 2);

    let pb = &data["PB"];
    assert_eq!(pb["total_hours"], 1);
    assert_eq!(pb["total_entries"], 1);
    assert_eq!(pb["clients"], json!(["Client B"]));
    assert_eq!(pb["projects"], json!(["Project B1"]));
    assert_eq!(pb["entries"][0]["duration"], 1);

    let unassigned = &data["_UNASSIGNED_"];
    assert_eq!(unassigned["total_hours"], 2);
    assert_eq!(unassigned["total_entries"], 2);
    assert_eq!(unassigned["clients"], json!(["Client C", "Client D"]));
    assert_eq!(unassigned["projects"], json!(["Project C1", "Project D1"]));

    // Date limits.
    let day = admin
        .get(&format!(
            "{UNPAID}?start_date=2026-03-03&end_date=2026-03-03"
        ))
        .await;
    assert_eq!(day.status, 200, "{}", day.json);
    assert_eq!(day.json["data"]["MM"]["total_entries"], 1);
    assert_eq!(day.json["data"]["MM"]["total_hours"], 0.5);
    assert!(day.json["data"].get("PB").is_none());
    let from = admin.get(&format!("{UNPAID}?start_date=2026-03-04")).await;
    assert_eq!(from.json["data"]["MM"]["total_entries"], 1);
    assert_eq!(from.json["data"]["MM"]["total_hours"], 2);

    // Another field name gives no groups (there is no such custom field).
    let other = admin
        .get(&format!("{UNPAID}?salesman_field_name=rep"))
        .await;
    assert_eq!(other.json["data"].as_object().unwrap().len(), 1);
    assert_eq!(other.json["data"]["_UNASSIGNED_"]["total_entries"], 6);

    // Wrong dates are refused.
    for (query, field) in [
        ("start_date=03/02/2026", "start_date"),
        ("end_date=soon", "end_date"),
    ] {
        let reply = admin.get(&format!("{UNPAID}?{query}")).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
    }
}

#[tokio::test]
async fn reports_are_generated_and_sent_to_the_mapped_salesmen() {
    let app = app().await;
    let (ann, admin) = (app.member().await, app.admin().await);
    let _ = seed_unpaid(&app, ann.user_id).await;
    mapping(
        &admin,
        json!({"salesman_initial": "MM", "email_address": "mm@example.test"}),
    )
    .await;
    // An inactive mapping does not count as an email.
    let pb = mapping(
        &admin,
        json!({"salesman_initial": "PB", "email_address": "pb@example.test", "is_active": false}),
    )
    .await;
    let pb_id = pb["id"].as_i64().unwrap();

    // Without sending: every salesman with unpaid hours, except the unassigned group.
    let reply = admin
        .post(GENERATE, json!({"salesman_field_name": "salesman"}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["total_salesmen"], 2);
    assert_eq!(reply.json["emails_sent"], json!([]));
    let mm = &reply.json["reports"]["MM"];
    assert_eq!(mm["salesman_initial"], "MM");
    assert_eq!(mm["total_hours"], 3.5);
    assert_eq!(mm["total_entries"], 3);
    assert_eq!(mm["clients"], json!(["Client A"]));
    assert_eq!(mm["projects"], json!(["Project A1"]));
    assert_eq!(mm["entries"].as_array().unwrap().len(), 3);
    assert_eq!(reply.json["reports"]["PB"]["total_hours"], 1);
    assert!(reply.json["reports"].get("_UNASSIGNED_").is_none());
    assert!(app.mails().await.is_empty());

    // Sending: only the salesman with an active email gets a mail; the other is left out.
    let reply = admin
        .post(
            GENERATE,
            json!({"start_date": "2026-03-01", "end_date": "2026-03-31", "send_emails": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["total_salesmen"], 1);
    assert!(reply.json["reports"].get("PB").is_none());
    assert_eq!(
        reply.json["emails_sent"],
        json!([{"salesman": "MM", "email": "mm@example.test", "status": "sent"}])
    );
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["mm@example.test".to_owned()]);
    assert_eq!(mails[0].subject, "Unpaid Hours Report - MM");
    assert!(
        mails[0].text.contains("Unpaid Hours Report for MM"),
        "{}",
        mails[0].text
    );
    assert!(
        mails[0].text.contains("Total Hours: 3.5"),
        "{}",
        mails[0].text
    );
    assert!(
        mails[0].text.contains("Total Entries: 3"),
        "{}",
        mails[0].text
    );
    assert!(
        mails[0].text.contains("Clients: Client A"),
        "{}",
        mails[0].text
    );
    assert!(
        mails[0].text.contains("Projects: Project A1"),
        "{}",
        mails[0].text
    );
    assert!(
        mails[0]
            .text
            .contains("Please review the attached report for details.")
    );
    let html = mails[0].html.clone().unwrap_or_default();
    assert!(html.contains("Unpaid Hours Report"));
    assert!(html.contains("Client A"));
    assert!(html.contains("work one"));

    // A mapping whose address is wrong gives an error entry, not a stopped report.
    admin
        .put(
            &format!("{MAPPINGS}/{pb_id}"),
            json!({"email_address": "not an address", "is_active": true}),
        )
        .await;
    app.write(|tx| {
        tx.execute("DELETE FROM core_mail_queue", [])?;
        Ok(())
    })
    .await;
    let reply = admin.post(GENERATE, json!({"send_emails": true})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["total_salesmen"], 2);
    let sent = reply.json["emails_sent"].as_array().unwrap();
    assert_eq!(sent.len(), 2);
    let bad = sent.iter().find(|e| e["salesman"] == "PB").unwrap();
    assert_eq!(bad["status"], "error");
    assert_eq!(bad["error"], "An unexpected error occurred");

    // Wrong dates are refused before anything is sent.
    for (body, field) in [
        (json!({"start_date": "03/01/2026"}), "start_date"),
        (json!({"end_date": "never"}), "end_date"),
    ] {
        let reply = admin.post(GENERATE, body).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
        assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
    }
}
