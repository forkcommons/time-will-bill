use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const API: &str = "/api/reports/scheduled";
const VIEWS: &str = "/api/reports/saved-views";

async fn app() -> TestApp {
    let app = TestApp::new(vec![twb_timedreports::area()]).await;
    app.write(|tx| {
        tx.set_setting("app_base_url", "https://office.example.test/")?;
        Ok(())
    })
    .await;
    app
}

async fn add_view(app: &TestApp, owner_id: i64, name: &str, config: &str) -> i64 {
    let name = name.to_owned();
    let config = config.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO saved_report_views (name, owner_id, scope, config_json,
                 iterative_report_generation, iterative_custom_field_name, created_at, updated_at)
             VALUES (?1, ?2, 'private', ?3, 0, NULL, ?4, ?4)",
            twb_core::rusqlite::params![name, owner_id, config, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn set_view_config(app: &TestApp, view_id: i64, config: &'static str) {
    app.write(move |tx| {
        tx.execute(
            "UPDATE saved_report_views SET config_json = ?1 WHERE id = ?2",
            twb_core::rusqlite::params![config, view_id],
        )?;
        Ok(())
    })
    .await;
}

async fn add_client(app: &TestApp, name: &str, active: bool, custom_fields: Option<Value>) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, custom_fields, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            twb_core::rusqlite::params![
                name,
                if active { "active" } else { "inactive" },
                custom_fields.map(|v| v.to_string()),
                now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_project(app: &TestApp, name: &str, client_id: i64) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO projects (name, client_id, hourly_rate, billable, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, 'active', ?4, ?4)",
            twb_core::rusqlite::params![name, client_id, twb_core::Dec4::parse("100")?, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_entry(
    app: &TestApp,
    user_id: i64,
    project_id: i64,
    date: &'static str,
    hours: i64,
    billable: bool,
) {
    app.write(move |tx| {
        let now = tx.now();
        let seconds = hours * 3600;
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, paid, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?3 || 'T08:00:00Z', ?3 || 'T17:00:00Z', ?4, ?5, 0, ?6, ?6)",
            twb_core::rusqlite::params![user_id, project_id, date, seconds, billable, now],
        )?;
        Ok(())
    })
    .await;
}

async fn create_schedule(who: &Client, body: Value) -> i64 {
    let reply = who.post(API, body).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    reply.json["schedule"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn schedules_are_made_listed_and_only_the_owner_changes_them() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let ann_id = ann.user_id;
    let view = add_view(
        &app,
        ann_id,
        "Monthly time",
        r#"{"report":"time-entries","filters":{}}"#,
    )
    .await;

    let choices = ann.get(VIEWS).await;
    assert_eq!(choices.status, 200, "{}", choices.json);
    assert_eq!(
        choices.json,
        json!({"saved_views": [{"id": view, "name": "Monthly time", "scope": "private"}]})
    );
    assert_eq!(
        bob.get(VIEWS).await.json["saved_views"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // Missing fields and a missing custom field name.
    for body in [
        json!({"recipients": "a@example.test", "cadence": "daily"}),
        json!({"saved_view_id": view, "cadence": "daily"}),
        json!({"saved_view_id": view, "recipients": "a@example.test"}),
    ] {
        let reply = ann.post(API, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["success"], false);
        assert_eq!(reply.json["error"], "Please fill in all required fields.");
    }
    let no_field = ann
        .post(
            API,
            json!({"saved_view_id": view, "recipients": "a@example.test", "cadence": "daily", "split_by_custom_field": true}),
        )
        .await;
    assert_eq!(no_field.status, 400);
    assert_eq!(
        no_field.json["error"],
        "Please specify a custom field name when enabling report iteration."
    );
    let no_view = ann
        .post(
            API,
            json!({"saved_view_id": 999, "recipients": "a@example.test", "cadence": "daily"}),
        )
        .await;
    assert_eq!(no_view.status, 400);
    assert_eq!(no_view.json["error"], "Saved report view not found.");
    // Another person's private view is not found for bob (the base scope rule).
    let other = bob
        .post(
            API,
            json!({"saved_view_id": view, "recipients": "b@example.test", "cadence": "daily"}),
        )
        .await;
    assert_eq!(other.status, 400);
    assert_eq!(other.json["error"], "Saved report view not found.");

    // Create with the form-like text id and booleans.
    let reply = ann
        .post(
            API,
            json!({
                "saved_view_id": format!("{view}"),
                "recipients": " first@example.test , second@example.test ",
                "cadence": "daily",
                "cron": "0 8 * * *",
                "timezone": "Europe/Rome",
                "split_by_custom_field": "0",
                "use_last_month_dates": false
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["schedule"]["saved_view_name"], "Monthly time");
    assert_eq!(
        reply.json["schedule"]["recipients"],
        "first@example.test , second@example.test"
    );
    assert_eq!(reply.json["schedule"]["cadence"], "daily");
    assert_eq!(
        reply.json["schedule"]["next_run_at"],
        "2026-03-05T08:00:00Z"
    );
    let id = reply.json["schedule"]["id"].as_i64().unwrap();

    // The list: own for a member, all for an administrator.
    let ann_list = ann.get(API).await;
    assert_eq!(ann_list.status, 200, "{}", ann_list.json);
    let schedules = ann_list.json["schedules"].as_array().unwrap();
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0]["id"], id);
    assert_eq!(schedules[0]["saved_view_id"], view);
    assert_eq!(schedules[0]["saved_view_name"], "Monthly time");
    assert_eq!(schedules[0]["active"], true);
    assert_eq!(schedules[0]["created_by"], ann_id);
    assert_eq!(schedules[0]["email_distribution_mode"], "single");
    assert_eq!(schedules[0]["last_run_at"], Value::Null);
    assert_eq!(
        bob.get(API).await.json["schedules"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        admin.get(API).await.json["schedules"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Toggle: only the creator or an administrator.
    let denied = bob.post(&format!("{API}/{id}/toggle"), json!({})).await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    assert_eq!(denied.json["error"], "Permission denied");
    let off = ann.post(&format!("{API}/{id}/toggle"), json!({})).await;
    assert_eq!(off.status, 200, "{}", off.json);
    assert_eq!(off.json["active"], false);
    let on = admin.post(&format!("{API}/{id}/toggle"), json!({})).await;
    assert_eq!(on.json["active"], true);

    // Update: owner only; a cadence change moves the next run.
    let updated = ann
        .put(
            &format!("/api/v1/reports/scheduled/{id}"),
            json!({"recipients": "only@example.test", "cadence": "weekly"}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["message"], "Schedule updated successfully.");
    assert_eq!(updated.json["schedule"]["recipients"], "only@example.test");
    assert_eq!(updated.json["schedule"]["cadence"], "weekly");
    assert_eq!(
        updated.json["schedule"]["next_run_at"],
        "2026-03-09T08:00:00Z"
    );
    assert_eq!(
        bob.put(
            &format!("/api/v1/reports/scheduled/{id}"),
            json!({"recipients": "x@example.test"})
        )
        .await
        .status,
        403
    );

    // Trigger of an inactive schedule is refused; another person may not trigger.
    ann.post(&format!("{API}/{id}/toggle"), json!({})).await;
    let inactive = ann.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(inactive.status, 400, "{}", inactive.json);
    assert_eq!(inactive.json["error"], "Schedule not found or inactive.");
    let forbidden = bob.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(forbidden.status, 403);
    assert_eq!(forbidden.json["error"], "Permission denied");

    // Delete: only the creator.
    let denied = bob.delete(&format!("{API}/{id}")).await;
    assert_eq!(denied.status, 400, "{}", denied.json);
    assert_eq!(denied.json["success"], false);
    assert_eq!(
        denied.json["error"],
        "You do not have permission to delete this schedule."
    );
    let deleted = ann.delete(&format!("{API}/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["success"], true);
    assert_eq!(
        ann.get(API).await.json["schedules"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn a_trigger_sends_the_scheduled_email_and_moves_the_next_run() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let client = add_client(&app, "Acme", true, None).await;
    let project = add_project(&app, "Website", client).await;
    add_entry(&app, admin_id, project, "2026-03-03", 2, true).await;
    let view = add_view(
        &app,
        admin_id,
        "Monthly time",
        r#"{"report":"time-entries","filters":{"start_date":"2026-03-01","end_date":"2026-03-04"}}"#,
    )
    .await;
    let id = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": "one@example.test, two@example.test", "cadence": "daily"}),
    )
    .await;

    let reply = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["message"], "Report sent to 2 recipients.");
    assert_eq!(reply.json["sent_count"], 2);

    let mails = app.mails().await;
    assert_eq!(mails.len(), 2);
    let to: Vec<&str> = mails.iter().map(|m| m.to[0].as_str()).collect();
    assert_eq!(to, vec!["one@example.test", "two@example.test"]);
    for mail in &mails {
        assert_eq!(mail.subject, "Scheduled Report: Monthly time");
        assert!(mail.text.contains("Scheduled Report: Monthly time"));
        assert!(mail.text.contains("Generated at:"));
        let html = mail.html.as_deref().unwrap();
        assert!(html.contains("<h1>Monthly time</h1>"));
        assert!(html.contains("<th>Date</th>"));
        assert!(html.contains("<th>Project</th>"));
        assert!(html.contains("Website"));
        assert!(html.contains("Acme"));
        assert!(html.contains("2"));
    }

    // The schedule moved its runs.
    let schedules = admin.get(API).await.json;
    let schedule = &schedules["schedules"][0];
    assert_eq!(schedule["last_run_at"], "2026-03-04T10:00:00Z");
    assert_eq!(schedule["next_run_at"], "2026-03-05T08:00:00Z");
}

#[tokio::test]
async fn a_split_schedule_sends_one_mail_per_custom_field_value() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let mm_client = add_client(&app, "MM Client", true, Some(json!({"salesman": "MM"}))).await;
    let pb_client = add_client(&app, "PB Client", true, Some(json!({"salesman": "PB"}))).await;
    let zz_client = add_client(&app, "ZZ Client", false, Some(json!({"salesman": "ZZ"}))).await;
    let mm_project = add_project(&app, "MM Project", mm_client).await;
    let pb_project = add_project(&app, "PB Project", pb_client).await;
    let zz_project = add_project(&app, "ZZ Project", zz_client).await;
    add_entry(&app, admin_id, mm_project, "2026-03-02", 2, true).await;
    add_entry(&app, admin_id, pb_project, "2026-03-03", 1, true).await;
    add_entry(&app, admin_id, zz_project, "2026-02-01", 1, true).await;
    // Salesman mapping for MM only; PB falls back to the default recipients.
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO salesman_email_mappings (salesman_initial, email_address, is_active, created_at, updated_at)
             VALUES ('MM', 'mm@example.test', 1, ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    let view = add_view(
        &app,
        admin_id,
        "Sales report",
        r#"{"report":"time-entries","filters":{"start_date":"2026-03-01","end_date":"2026-03-04"}}"#,
    )
    .await;
    let id = create_schedule(
        &admin,
        json!({
            "saved_view_id": view,
            "recipients": "fallback@example.test",
            "cadence": "daily",
            "split_by_custom_field": true,
            "custom_field_name": "salesman",
            "email_distribution_mode": "mapping"
        }),
    )
    .await;

    let reply = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["sent_count"], 2);
    assert_eq!(
        reply.json["message"],
        "Reports sent for 2 unique salesman values to 1 recipient(s)."
    );
    let mails = app.mails().await;
    assert_eq!(mails.len(), 2);
    let mm_mail = mails
        .iter()
        .find(|m| m.to == vec!["mm@example.test".to_owned()])
        .expect("MM mail");
    assert_eq!(
        mm_mail.subject,
        "Scheduled Report: Sales report - salesman=MM"
    );
    let mm_html = mm_mail.html.as_deref().unwrap();
    assert!(mm_html.contains("Filter: salesman = MM"));
    assert!(mm_html.contains("MM Project"));
    assert!(!mm_html.contains("PB Project"));
    let pb_mail = mails
        .iter()
        .find(|m| m.to == vec!["fallback@example.test".to_owned()])
        .expect("PB mail");
    assert_eq!(
        pb_mail.subject,
        "Scheduled Report: Sales report - salesman=PB"
    );
    assert!(pb_mail.html.as_deref().unwrap().contains("PB Project"));
    assert!(!pb_mail.html.as_deref().unwrap().contains("ZZ Project"));

    // Template mode: {value_lower} in the address.
    let updated = admin
        .put(
            &format!("/api/v1/reports/scheduled/{id}"),
            json!({"email_distribution_mode": "template", "recipient_email_template": "{value_lower}@dept.example.test"}),
        )
        .await;
    // The old update does not change the distribution mode; set it directly for the next run.
    let _ = updated;
    app.write(move |tx| {
        tx.execute(
            "UPDATE report_email_schedules SET email_distribution_mode = 'template',
                 recipient_email_template = '{value_lower}@dept.example.test' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    let before = app.mails().await.len();
    let replied = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(replied.status, 200, "{}", replied.json);
    assert_eq!(replied.json["sent_count"], 2);
    let after = app.mails().await;
    let new_to: Vec<&str> = after[before..].iter().map(|m| m.to[0].as_str()).collect();
    assert_eq!(new_to, vec!["mm@dept.example.test", "pb@dept.example.test"]);

    // No value of the field: the trigger says so.
    let none = create_schedule(
        &admin,
        json!({
            "saved_view_id": view,
            "recipients": "fallback@example.test",
            "cadence": "daily",
            "split_by_custom_field": true,
            "custom_field_name": "no_such_field"
        }),
    )
    .await;
    let none_reply = admin
        .post(&format!("{API}/{none}/trigger"), json!({}))
        .await;
    assert_eq!(none_reply.status, 400, "{}", none_reply.json);
    assert_eq!(
        none_reply.json["error"],
        "No unique values found for custom field 'no_such_field'"
    );

    // Monthly with the previous calendar month as the date range.
    app.set_now("2026-03-01T09:00:00Z");
    add_entry(&app, admin_id, mm_project, "2026-02-15", 3, true).await;
    let monthly = create_schedule(
        &admin,
        json!({
            "saved_view_id": view,
            "recipients": "fallback@example.test",
            "cadence": "monthly",
            "split_by_custom_field": true,
            "custom_field_name": "salesman",
            "use_last_month_dates": true
        }),
    )
    .await;
    let before = app.mails().await.len();
    let reply = admin
        .post(&format!("{API}/{monthly}/trigger"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let after = app.mails().await;
    let feb = after[before..]
        .iter()
        .find(|m| m.subject.contains("salesman=MM"))
        .unwrap();
    let feb_html = feb.html.as_deref().unwrap();
    assert!(feb_html.contains("2026-02-15"));
    assert!(!feb_html.contains("2026-03-02"));
}

#[tokio::test]
async fn the_iterative_setting_of_a_saved_view_splits_the_report() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let client = add_client(&app, "Iter Client", true, Some(json!({"salesman": "IT"}))).await;
    let project = add_project(&app, "Iter Project", client).await;
    add_entry(&app, admin_id, project, "2026-03-03", 1, true).await;
    let view = add_view(
        &app,
        admin_id,
        "Iterative",
        r#"{"report":"time-entries","filters":{"start_date":"2026-03-01","end_date":"2026-03-04"}}"#,
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE saved_report_views SET iterative_report_generation = 1, iterative_custom_field_name = 'salesman' WHERE id = ?1",
            [view],
        )?;
        Ok(())
    })
    .await;
    let id = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": "iter@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["sent_count"], 1);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(
        mails[0].subject,
        "Scheduled Report: Iterative - salesman=IT"
    );
}

#[tokio::test]
async fn fix_removes_or_deactivates_or_reactivates_a_schedule() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let ann_id = ann.user_id;
    let view = add_view(&app, ann_id, "Fix me", r#"{"report":"time-entries"}"#).await;
    let id = create_schedule(
        &ann,
        json!({"saved_view_id": view, "recipients": "fix@example.test", "cadence": "daily"}),
    )
    .await;

    // Another person cannot fix it.
    let denied = bob
        .post(&format!("/api/v1/reports/scheduled/{id}/fix"), json!({}))
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    assert_eq!(
        denied.json["error"],
        "You do not have permission to fix this schedule."
    );

    set_view_config(&app, view, "not json").await;
    let parsed = ann
        .post(&format!("/api/v1/reports/scheduled/{id}/fix"), json!({}))
        .await;
    assert_eq!(parsed.status, 200, "{}", parsed.json);
    assert_eq!(parsed.json["outcome"], "deactivated");
    assert_eq!(
        parsed.json["message"],
        "Scheduled report deactivated: could not parse configuration."
    );
    let schedule = &ann.get(API).await.json["schedules"][0];
    assert_eq!(schedule["active"], false);

    set_view_config(&app, view, "[]").await;
    let invalid = admin
        .post(&format!("/api/v1/reports/scheduled/{id}/fix"), json!({}))
        .await;
    assert_eq!(invalid.json["outcome"], "deactivated");
    assert_eq!(
        invalid.json["message"],
        "Scheduled report deactivated: invalid configuration."
    );

    set_view_config(&app, view, r#"{"report":"time-entries"}"#).await;
    let reactivated = ann
        .post(&format!("/api/v1/reports/scheduled/{id}/fix"), json!({}))
        .await;
    assert_eq!(reactivated.status, 200, "{}", reactivated.json);
    assert_eq!(reactivated.json["outcome"], "reactivated");
    assert_eq!(
        reactivated.json["message"],
        "Scheduled report validated and reactivated."
    );
    let schedule = &ann.get(API).await.json["schedules"][0];
    assert_eq!(schedule["active"], true);

    // The screen delete door.
    let removed = ann
        .post(&format!("/api/v1/reports/scheduled/{id}/delete"), json!({}))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(removed.json["success"], true);
    assert_eq!(
        ann.get(API).await.json["schedules"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn process_scheduled_reports_sends_due_schedules_only() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let client = add_client(&app, "Due client", true, None).await;
    let project = add_project(&app, "Due project", client).await;
    add_entry(&app, admin_id, project, "2026-03-03", 1, true).await;
    let view = add_view(
        &app,
        admin_id,
        "Due view",
        r#"{"report":"time-entries","filters":{"start_date":"2026-03-01","end_date":"2026-03-04"}}"#,
    )
    .await;
    let due = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": "due@example.test", "cadence": "daily"}),
    )
    .await;
    let idle = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": "idle@example.test", "cadence": "monthly"}),
    )
    .await;
    admin.post(&format!("{API}/{idle}/toggle"), json!({})).await;

    // At 10:00 the daily run of tomorrow is not due.
    app.run_job("process_scheduled_reports").await;
    assert_eq!(app.mails().await.len(), 0);

    app.set_now("2026-03-05T08:00:00Z");
    app.run_job("process_scheduled_reports").await;
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["due@example.test".to_owned()]);
    assert_eq!(mails[0].subject, "Scheduled Report: Due view");
    let schedules = admin.get(API).await.json;
    let due_row = schedules["schedules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == due)
        .unwrap();
    assert_eq!(due_row["next_run_at"], "2026-03-06T08:00:00Z");
    // A second run of the job sends nothing again.
    app.run_job("process_scheduled_reports").await;
    assert_eq!(app.mails().await.len(), 1);
}

#[tokio::test]
async fn weekly_summaries_go_to_people_who_asked_and_never_twice() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET notification_weekly_summary = 1, full_name = 'Ann Example',
                 email = 'ann@example.test' WHERE id = ?1",
            [admin_id],
        )?;
        tx.execute(
            "UPDATE users SET notification_weekly_summary = 0, email = 'bob@example.test' WHERE id = ?1",
            [bob_id],
        )?;
        Ok(())
    })
    .await;
    let client = add_client(&app, "Week client", true, None).await;
    let p1 = add_project(&app, "Alpha", client).await;
    let p2 = add_project(&app, "Beta", client).await;
    add_entry(&app, admin_id, p1, "2026-03-03", 2, true).await;
    add_entry(&app, admin_id, p2, "2026-03-04", 1, true).await;
    // An entry of 8 days before the Monday is outside the week.
    add_entry(&app, admin_id, p1, "2026-03-01", 5, true).await;
    add_entry(&app, bob_id, p1, "2026-03-03", 4, true).await;

    // Monday 9 March 2026 at 08:00.
    app.set_now("2026-03-09T08:00:00Z");
    app.run_job("send_weekly_summaries").await;
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["ann@example.test".to_owned()]);
    assert_eq!(
        mails[0].subject,
        "Your Weekly Time Summary (2026-03-02 to 2026-03-09)"
    );
    assert!(mails[0].text.contains("Hello Ann Example"));
    assert!(mails[0].text.contains("Total Hours: 3.0"));
    assert!(mails[0].text.contains("- Alpha: 2.0 hours"));
    assert!(mails[0].text.contains("- Beta: 1.0 hours"));
    let html = mails[0].html.as_deref().unwrap();
    assert!(html.contains("Your Weekly Summary"));
    assert!(html.contains("Ann Example"));
    assert!(html.contains("View Detailed Reports"));
    assert!(html.contains("https://office.example.test/reports"));

    // A second run on the same Monday sends nothing.
    app.run_job("send_weekly_summaries").await;
    assert_eq!(app.mails().await.len(), 1);

    // Tuesday is not the day of the weekly summary.
    app.set_now("2026-03-10T08:00:00Z");
    app.run_job("send_weekly_summaries").await;
    assert_eq!(app.mails().await.len(), 1);
}

#[tokio::test]
async fn monthly_unpaid_hours_mail_goes_to_mapped_salesmen_once() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let mm = add_client(&app, "Unpaid Client", true, Some(json!({"salesman": "MM"}))).await;
    let project = add_project(&app, "Unpaid Project", mm).await;
    // February 2026, unpaid billable hours.
    add_entry(&app, admin_id, project, "2026-02-15", 2, true).await;
    // An entry in March is not in last month.
    add_entry(&app, admin_id, project, "2026-03-03", 4, true).await;
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO salesman_email_mappings (salesman_initial, email_address, is_active, created_at, updated_at)
             VALUES ('MM', 'mm@example.test', 1, ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;

    // The first day of March at 09:00.
    app.set_now("2026-03-01T09:00:00Z");
    app.run_job("send_monthly_unpaid_hours_reports").await;
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["mm@example.test".to_owned()]);
    assert_eq!(
        mails[0].subject,
        "Monthly Unpaid Hours Report - MM (2026-02-01 to 2026-02-28)"
    );
    let html = mails[0].html.as_deref().unwrap();
    assert!(html.contains("Unpaid Hours Report"));
    assert!(html.contains("Total Unpaid Hours"));
    assert!(html.contains("2.00"));
    assert!(html.contains("Unpaid Project"));
    assert!(html.contains("Unpaid Client"));
    assert!(html.contains("View Reports in Time Will Bill"));
    assert!(html.contains("https://office.example.test/reports"));

    // The same month runs once only, and another day does nothing.
    app.run_job("send_monthly_unpaid_hours_reports").await;
    assert_eq!(app.mails().await.len(), 1);
    app.set_now("2026-03-02T09:00:00Z");
    app.run_job("send_monthly_unpaid_hours_reports").await;
    assert_eq!(app.mails().await.len(), 1);
}

async fn add_expense(
    app: &TestApp,
    user_id: i64,
    project_id: i64,
    title: &str,
    amount: &str,
    tax: &str,
) {
    let title = title.to_owned();
    let amount = twb_core::Dec4::parse(amount).unwrap();
    let tax = twb_core::Dec4::parse(tax).unwrap();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO expenses (user_id, project_id, client_id, title, category, amount, tax_amount,
                 currency_code, status, expense_date, created_at, updated_at)
             VALUES (?1, ?2, (SELECT client_id FROM projects WHERE id = ?2), ?3, 'office', ?4, ?5,
                 'EUR', 'approved', '2026-03-02', ?6, ?6)",
            twb_core::rusqlite::params![user_id, project_id, title, amount, tax, now],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn a_mail_shows_amounts_only_while_the_schedule_owner_may_see_prices() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let client = add_client(&app, "Cost client", true, None).await;
    let project = add_project(&app, "Cost project", client).await;
    add_expense(&app, admin_id, project, "Paper", "10", "2").await;
    let view = add_view(
        &app,
        admin_id,
        "Expenses march",
        r#"{"data_source":"expenses","filters":{"start_date":"2026-03-01","end_date":"2026-03-04"}}"#,
    )
    .await;
    let id = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": "costs@example.test", "cadence": "daily"}),
    )
    .await;

    // The admin owns the schedule and sees prices: the mail has the amounts.
    let first = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(first.status, 200, "{}", first.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    let html = mails[0].html.as_deref().unwrap();
    assert!(html.contains("Total Amount:</strong> 12.00"), "{html}");
    assert!(html.contains("<th>Amount</th>"));
    assert!(html.contains("<th>Total Amount</th>"));
    assert!(html.contains("Paper"));

    // Take `see_prices` away from the owner: the next mail of the same schedule has no amounts.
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
    let second = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(second.status, 200, "{}", second.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 2);
    let html = mails[1].html.as_deref().unwrap();
    assert!(!html.contains("Total Amount"), "{html}");
    assert!(!html.contains("<th>Amount</th>"), "{html}");
    assert!(!html.contains("12.00"), "{html}");
    assert!(html.contains("Paper"));
}

#[tokio::test]
async fn a_chosen_day_and_hour_sets_the_next_run_of_a_schedule() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let view = add_view(
        &app,
        admin_id,
        "Chosen days",
        r#"{"report":"time-entries"}"#,
    )
    .await;
    let reply = admin
        .post(
            API,
            json!({
                "saved_view_id": view,
                "recipients": "days@example.test",
                "cadence": "custom-cron",
                "cron": "0 9 * * 1,3"
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["schedule"]["cadence"], "custom-cron");
    // Wednesday 4 March 2026 at 10:00: Monday 9 March at 09:00 is the next chosen time.
    assert_eq!(
        reply.json["schedule"]["next_run_at"],
        "2026-03-09T09:00:00Z"
    );
}

#[tokio::test]
async fn a_schedule_on_a_team_view_uses_the_schedule_owners_scope() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    let admin_client = add_client(&app, "Secret Admin Client", true, None).await;
    let admin_project = add_project(&app, "AdminSecret", admin_client).await;
    add_entry(&app, admin_id, admin_project, "2026-03-03", 2, true).await;
    let bob_client = add_client(&app, "Bob Client", true, None).await;
    let bob_project = add_project(&app, "BobWork", bob_client).await;
    add_entry(&app, bob_id, bob_project, "2026-03-03", 1, true).await;
    let view = add_view(
        &app,
        admin_id,
        "Team hours",
        r#"{"report":"time-entries","filters":{"start_date":"2026-03-01","end_date":"2026-03-04"}}"#,
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE saved_report_views SET scope = 'team' WHERE id = ?1",
            [view],
        )?;
        Ok(())
    })
    .await;
    let id = create_schedule(
        &bob,
        json!({"saved_view_id": view, "recipients": "bob@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = bob.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    let html = mails[0].html.clone().unwrap_or_default();
    assert!(html.contains("BobWork"), "{html}");
    assert!(!html.contains("AdminSecret"), "{html}");
}

#[tokio::test]
async fn a_member_cannot_get_receivables_through_a_scheduled_report() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    let client = add_client(&app, "Secret Admin Client", true, None).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status,
                 payment_status, subtotal, tax_amount, total_amount, currency_code, created_by, created_at, updated_at)
             VALUES ('INV-SECRET', 'Secret Admin Client', ?1, '2026-02-01', '2026-02-15', 'sent', 'unpaid',
                 100, 0, 100, 'EUR', ?2, ?3, ?3)",
            twb_core::rusqlite::params![client, admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let view = add_view(
        &app,
        bob_id,
        "Bob receivables",
        r#"{"data_source":"receivables","filters":{}}"#,
    )
    .await;
    let id = create_schedule(
        &bob,
        json!({"saved_view_id": view, "recipients": "bob@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = bob.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    assert!(app.mails().await.is_empty());
}

#[tokio::test]
async fn a_one_day_filter_sends_only_that_day() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let client = add_client(&app, "Acme", true, None).await;
    let project = add_project(&app, "Website", client).await;
    add_entry(&app, admin_id, project, "2026-03-03", 2, true).await;
    add_entry(&app, admin_id, project, "2026-03-04", 3, true).await;
    let view = add_view(
        &app,
        admin_id,
        "One day",
        r#"{"report":"time-entries","filters":{"start_date":"2026-03-03","end_date":"2026-03-03"}}"#,
    )
    .await;
    let id = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": "one@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    let html = mails[0].html.clone().unwrap_or_default();
    assert!(html.contains("<td>2026-03-03</td>"), "{html}");
    assert!(!html.contains("<td>2026-03-04</td>"), "{html}");
}

#[tokio::test]
async fn update_refuses_empty_recipients_and_an_empty_run_does_not_advance() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let client = add_client(&app, "Acme", true, None).await;
    let project = add_project(&app, "Website", client).await;
    add_entry(&app, admin_id, project, "2026-03-03", 2, true).await;
    let view = add_view(
        &app,
        admin_id,
        "Monthly time",
        r#"{"report":"time-entries","filters":{}}"#,
    )
    .await;
    let id = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": "one@example.test", "cadence": "daily"}),
    )
    .await;
    let updated = admin
        .put(
            &format!("/api/v1/reports/scheduled/{id}"),
            json!({"recipients": ""}),
        )
        .await;
    assert_eq!(updated.status, 400, "{}", updated.json);
    let still: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT recipients FROM report_email_schedules WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(still, "one@example.test");
    let before: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT next_run_at FROM report_email_schedules WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    // A row with nothing to send must not move its next run.
    app.write(move |tx| {
        tx.execute(
            "UPDATE report_email_schedules SET recipients = '' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    let trigger = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(trigger.status, 400, "{}", trigger.json);
    assert!(app.mails().await.is_empty());
    let after: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT next_run_at FROM report_email_schedules WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(after, before);
}

#[tokio::test]
async fn unpaid_only_honours_the_user_and_project_filters_by_id() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    let admin_client = add_client(&app, "Admin Client", true, None).await;
    let admin_project = add_project(&app, "AdminProject", admin_client).await;
    add_entry(&app, admin_id, admin_project, "2026-03-03", 2, true).await;
    let bob_client = add_client(&app, "Bob Client", true, None).await;
    let bob_project = add_project(&app, "BobProject", bob_client).await;
    add_entry(&app, bob_id, bob_project, "2026-03-03", 3, true).await;
    // Filter by user: only Bob's entry.
    let config_user = r#"{"data_source":"time_entries","filters":{"unpaid_only":true,"user_id":"USERID","start_date":"2026-03-01","end_date":"2026-03-05"}}"#
        .replace("USERID", &bob_id.to_string());
    let view_user = add_view(&app, admin_id, "Bob unpaid", &config_user).await;
    let id = create_schedule(
        &admin,
        json!({"saved_view_id": view_user, "recipients": "u@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await;
    let html = mails.last().unwrap().html.clone().unwrap_or_default();
    assert!(html.contains("BobProject"), "{html}");
    assert!(!html.contains("AdminProject"), "{html}");
    // Filter by project id: only that project.
    let config_project = r#"{"data_source":"time_entries","filters":{"unpaid_only":true,"project_id":"PID","start_date":"2026-03-01","end_date":"2026-03-05"}}"#
        .replace("PID", &bob_project.to_string());
    let view_project = add_view(&app, admin_id, "Bob project unpaid", &config_project).await;
    let id2 = create_schedule(
        &admin,
        json!({"saved_view_id": view_project, "recipients": "p@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = admin.post(&format!("{API}/{id2}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await;
    let html = mails.last().unwrap().html.clone().unwrap_or_default();
    assert!(html.contains("BobProject"), "{html}");
    assert!(!html.contains("AdminProject"), "{html}");
}

#[tokio::test]
async fn a_split_schedule_takes_the_custom_field_values_of_the_owners_scope() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    let admin_client = add_client(
        &app,
        "Admin Client",
        true,
        Some(json!({"salesman": "SECRET"})),
    )
    .await;
    let admin_project = add_project(&app, "AdminProject", admin_client).await;
    add_entry(&app, admin_id, admin_project, "2026-03-03", 2, true).await;
    let bob_client = add_client(
        &app,
        "Bob Client",
        true,
        Some(json!({"salesman": "BOBVAL"})),
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET created_by = ?1 WHERE id = ?2",
            [bob_id, bob_client],
        )?;
        Ok(())
    })
    .await;
    let bob_project = add_project(&app, "BobProject", bob_client).await;
    add_entry(&app, bob_id, bob_project, "2026-03-03", 1, true).await;
    let view = add_view(
        &app,
        bob_id,
        "Bob split",
        r#"{"report":"time-entries","filters":{"start_date":"2026-03-01","end_date":"2026-03-05"}}"#,
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE saved_report_views SET iterative_report_generation = 1,
                 iterative_custom_field_name = 'salesman' WHERE id = ?1",
            [view],
        )?;
        Ok(())
    })
    .await;
    let id = create_schedule(
        &bob,
        json!({"saved_view_id": view, "recipients": "bob@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = bob.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1, "only the owner's scope value");
    let html = mails[0].html.clone().unwrap_or_default();
    assert!(mails[0].text.contains("BOBVAL"), "{}", mails[0].text);
    assert!(!html.contains("SECRET"), "{html}");
}

#[tokio::test]
async fn the_default_end_date_of_a_schedule_is_the_owners_local_today() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let _admin_id = admin.user_id;
    let bob_id = bob.user_id;
    app.set_now("2026-03-04T02:00:00Z");
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET timezone = 'America/New_York' WHERE id = ?1",
            [bob_id],
        )?;
        Ok(())
    })
    .await;
    let client = add_client(&app, "Acme", true, None).await;
    let project = add_project(&app, "Website", client).await;
    add_entry(&app, bob_id, project, "2026-03-03", 1, true).await;
    add_entry(&app, bob_id, project, "2026-03-04", 2, true).await;
    let view = add_view(
        &app,
        bob_id,
        "Bob time",
        r#"{"report":"time-entries","filters":{}}"#,
    )
    .await;
    let id = create_schedule(
        &bob,
        json!({"saved_view_id": view, "recipients": "bob@example.test", "cadence": "daily"}),
    )
    .await;
    let reply = bob.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    let html = mails[0].html.clone().unwrap_or_default();
    // Office date is 4 March; Bob's local date in New York is 3 March.
    assert!(html.contains("<td>2026-03-03</td>"), "{html}");
    assert!(!html.contains("<td>2026-03-04</td>"), "{html}");
}

#[tokio::test]
async fn a_scheduled_mail_shows_amounts_by_the_rights_of_the_person_who_gets_it() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let with_prices = app.with_permissions(&["see_prices"]).await;
    let without_prices = app.with_permissions(&[]).await;
    let with_id = with_prices.user_id;
    let without_id = without_prices.user_id;
    let email_of = |id: i64| {
        let app = &app;
        async move {
            app.read(move |r| {
                Ok(
                    r.query_row("SELECT email FROM users WHERE id = ?1", [id], |x| {
                        x.get::<_, String>(0)
                    })?,
                )
            })
            .await
        }
    };
    let with_email = email_of(with_id).await;
    let without_email = email_of(without_id).await;
    let client = add_client(&app, "Cost client", true, None).await;
    let project = add_project(&app, "Cost project", client).await;
    add_expense(&app, admin_id, project, "Paper", "10", "2").await;
    let view = add_view(
        &app,
        admin_id,
        "Expenses march",
        r#"{"data_source":"expenses","filters":{"start_date":"2026-03-01","end_date":"2026-03-04"}}"#,
    )
    .await;
    let recipients = format!("{with_email}, {without_email}, outsider@example.test");
    let id = create_schedule(
        &admin,
        json!({"saved_view_id": view, "recipients": recipients, "cadence": "daily"}),
    )
    .await;

    let sent = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let mails = app.mails().await;
    let by_to = |to: &str| {
        mails
            .iter()
            .find(|m| m.to == vec![to.to_owned()])
            .unwrap_or_else(|| panic!("no mail to {to}: {mails:?}"))
    };
    assert!(
        by_to(&with_email)
            .html
            .as_deref()
            .unwrap_or("")
            .contains("12.00"),
        "{:?}",
        by_to(&with_email).html
    );
    assert!(
        !by_to(&without_email)
            .html
            .as_deref()
            .unwrap_or("")
            .contains("12.00"),
        "{:?}",
        by_to(&without_email).html
    );
    assert!(
        !by_to(&without_email)
            .html
            .as_deref()
            .unwrap_or("")
            .contains("Total Amount"),
        "{:?}",
        by_to(&without_email).html
    );
    // An address that is no person of the office follows the owner (an admin who sees prices).
    assert!(
        by_to("outsider@example.test")
            .html
            .as_deref()
            .unwrap_or("")
            .contains("12.00"),
        "{:?}",
        by_to("outsider@example.test").html
    );

    // Take `see_prices` from the owner: the person with the right still gets the amounts, the
    // outsider now follows the owner and gets none.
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
    let again = admin.post(&format!("{API}/{id}/trigger"), json!({})).await;
    assert_eq!(again.status, 200, "{}", again.json);
    let mails = app.mails().await;
    let second = |to: &str| {
        mails
            .iter()
            .rfind(|m| m.to == vec![to.to_owned()])
            .unwrap_or_else(|| panic!("no second mail to {to}"))
    };
    assert!(
        second(&with_email)
            .html
            .as_deref()
            .unwrap_or("")
            .contains("12.00"),
        "{:?}",
        second(&with_email).html
    );
    assert!(
        !second("outsider@example.test")
            .html
            .as_deref()
            .unwrap_or("")
            .contains("12.00"),
        "{:?}",
        second("outsider@example.test").html
    );
}
