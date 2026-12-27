use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/reports/builder";

#[allow(dead_code)]
struct World {
    app: TestApp,
    admin: Client,
    bob: Client,
    admin_id: i64,
    bob_id: i64,
    p1: i64,
    p2: i64,
}

async fn world() -> World {
    let app = TestApp::new(vec![twb_ownreports::area()]).await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    let (p1, p2) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, custom_fields, created_at, updated_at)
                 VALUES ('Acme', 'active', ?1, ?2, ?2)",
                twb_core::rusqlite::params![r#"{"salesman":"MM","region":"north"}"#, now],
            )?;
            let acme = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO clients (name, status, custom_fields, created_at, updated_at)
                 VALUES ('Beta', 'active', ?1, ?2, ?2)",
                twb_core::rusqlite::params![r#"{"salesman":"PB"}"#, now],
            )?;
            let beta = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, is_fixed_fee, hourly_rate, created_at, updated_at)
                 VALUES ('Website', ?1, 'active', 1, 0, ?2, ?3, ?3)",
                twb_core::rusqlite::params![acme, twb_core::Dec4::parse("100")?, now],
            )?;
            let p1 = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, is_fixed_fee, hourly_rate, created_at, updated_at)
                 VALUES ('Report', ?1, 'active', 1, 0, ?2, ?3, ?3)",
                twb_core::rusqlite::params![beta, twb_core::Dec4::parse("50")?, now],
            )?;
            let p2 = tx.last_insert_rowid();
            Ok((p1, p2))
        })
        .await;
    let work = |user: i64, project: i64, date: &str, hours: &str, billable: bool, paid: bool| {
        let app = &app;
        let date = date.to_owned();
        let hours = hours.to_owned();
        async move {
            app.write(move |tx| {
                let now = tx.now();
                let seconds = (twb_core::Dec4::parse(&hours)?.raw() * 3600) / 10_000;
                tx.execute(
                    "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                         duration_seconds, billable, paid, notes, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, 'Work', ?8, ?8)",
                    twb_core::rusqlite::params![
                        user,
                        project,
                        date,
                        format!("{date}T09:00:00Z"),
                        seconds,
                        billable,
                        paid,
                        now
                    ],
                )?;
                Ok(())
            })
            .await;
        }
    };
    work(admin_id, p1, "2026-03-02", "2", true, false).await;
    work(admin_id, p1, "2026-03-03", "1", false, false).await;
    work(bob_id, p2, "2026-03-03", "1.5", true, false).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO expenses (user_id, project_id, client_id, title, category, amount, tax_amount,
                 currency_code, status, expense_date, created_at, updated_at)
             VALUES (?1, ?2, (SELECT id FROM clients WHERE name = 'Acme'), 'Paper', 'office', ?3, ?4,
                 'EUR', 'approved', '2026-03-02', ?5, ?5)",
            twb_core::rusqlite::params![
                admin_id,
                p1,
                twb_core::Dec4::parse("10")?,
                twb_core::Dec4::parse("2")?,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, issue_date, due_date, status,
                 total_amount, currency_code, payment_status, created_by, created_at, updated_at)
             VALUES ('INV-1', 1, 'Acme', '2026-03-02', '2026-03-20', 'sent', ?1, 'EUR', 'fully_paid', ?2, ?3, ?3)",
            twb_core::rusqlite::params![twb_core::Dec4::parse("120")?, admin_id, now],
        )?;
        Ok(())
    })
    .await;
    World {
        app,
        admin,
        bob,
        admin_id,
        bob_id,
        p1,
        p2,
    }
}

async fn save_view(who: &Client, body: Value) -> (u16, Value) {
    let reply = who.post(&format!("{BASE}/save"), body).await;
    (reply.status, reply.json)
}

#[tokio::test]
async fn builder_saves_previews_lists_and_deletes_views() {
    let w = world().await;
    let (status, saved) = save_view(
        &w.admin,
        json!({
            "name": "March work",
            "scope": "private",
            "config": {"data_source": "time_entries", "components": ["table", "summary"],
                       "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}
        }),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["success"], true);
    assert_eq!(saved["action"], "created");
    let id = saved["view_id"].as_i64().unwrap();

    // Preview returns the old shape with the data of the filters.
    let preview = w
        .admin
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "time_entries", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["success"], true);
    assert_eq!(preview.json["data"]["data"].as_array().unwrap().len(), 3);
    assert_eq!(preview.json["data"]["summary"]["total_entries"], 3);
    assert_eq!(preview.json["data"]["summary"]["total_hours"], json!(4.5));
    assert_eq!(preview.json["data"]["limit"], 2000);
    assert_eq!(preview.json["data"]["truncated"], false);

    // The saved view page data and the data door.
    let view = w.admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(view.status, 200, "{}", view.json);
    assert_eq!(view.json["saved_view"]["name"], "March work");
    assert_eq!(view.json["config"]["data_source"], "time_entries");
    assert_eq!(view.json["report_data"]["summary"]["total_entries"], 3);
    let data = w.admin.get(&format!("{BASE}/{id}/data")).await;
    assert_eq!(data.status, 200, "{}", data.json);
    assert_eq!(data.json["summary"]["total_hours"], json!(4.5));

    // The list of own views.
    let list = w.admin.get(&format!("{BASE}/saved")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["saved_views"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["saved_views"][0]["view"]["id"], id);

    // Another person cannot see a private view; a saved view with the same name is updated.
    assert_eq!(w.bob.get(&format!("{BASE}/{id}")).await.status, 404);
    assert_eq!(w.bob.get(&format!("{BASE}/{id}/data")).await.status, 404);
    assert_eq!(w.bob.delete(&format!("{BASE}/{id}")).await.status, 404);
    let (status, updated) = save_view(
        &w.admin,
        json!({
            "name": "March work",
            "scope": "team",
            "config": {"data_source": "time_entries", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}
        }),
    )
    .await;
    assert_eq!(status, 200, "{updated}");
    assert_eq!(updated["action"], "updated");
    assert_eq!(updated["view_id"], id);
    // A team view can be read by another person, but not changed or deleted.
    assert_eq!(w.bob.get(&format!("{BASE}/{id}")).await.status, 200);
    assert_eq!(w.bob.delete(&format!("{BASE}/{id}")).await.status, 403);

    // Custom field values of active clients.
    let values = w
        .admin
        .get(&format!("{BASE}/custom-field-values?field_name=salesman"))
        .await;
    assert_eq!(values.status, 200, "{}", values.json);
    assert_eq!(values.json["values"], json!(["MM", "PB"]));
    let missing = w.admin.get(&format!("{BASE}/custom-field-values")).await;
    assert_eq!(missing.status, 400);

    // Delete removes the view.
    let gone = w.admin.delete(&format!("{BASE}/{id}")).await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    assert_eq!(w.admin.get(&format!("{BASE}/{id}")).await.status, 404);
}

#[tokio::test]
async fn report_data_covers_projects_expenses_and_invoices() {
    let w = world().await;
    let config = |source: &str, filters: Value| json!({"data_source": source, "filters": filters});
    let post = |body: Value| {
        let admin = w.admin.clone();
        async move {
            admin
                .post(&format!("{BASE}/preview"), json!({"config": body}))
                .await
        }
    };

    // Projects: name, client, status and the hours logged on each.
    let projects = post(config("projects", json!({"status": "active"}))).await;
    assert_eq!(projects.status, 200, "{}", projects.json);
    let rows = projects.json["data"]["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let website = rows.iter().find(|r| r["name"] == "Website").unwrap();
    assert_eq!(website["client"], "Acme");
    assert_eq!(website["total_hours"], json!(3));
    assert_eq!(projects.json["data"]["summary"]["total_projects"], 2);

    // Expenses: amount plus tax is the total.
    let expenses = post(config(
        "expenses",
        json!({"start_date": "2026-03-01", "end_date": "2026-03-04"}),
    ))
    .await;
    assert_eq!(expenses.status, 200, "{}", expenses.json);
    let row = &expenses.json["data"]["data"][0];
    assert_eq!(row["title"], "Paper");
    assert_eq!(row["amount"], json!(10));
    assert_eq!(row["total_amount"], json!(12));
    assert_eq!(row["project"], "Website");
    assert_eq!(row["client"], "Acme");
    assert_eq!(expenses.json["data"]["summary"]["total_amount"], json!(12));

    // Invoices: the live client name and the paid flag.
    let invoices = post(config(
        "invoices",
        json!({"start_date": "2026-03-01", "end_date": "2026-03-04"}),
    ))
    .await;
    assert_eq!(invoices.status, 200, "{}", invoices.json);
    let inv = &invoices.json["data"]["data"][0];
    assert_eq!(inv["invoice_number"], "INV-1");
    assert_eq!(inv["client_name"], "Acme");
    assert_eq!(inv["total_amount"], json!(120));
    assert_eq!(inv["is_paid"], true);
    assert_eq!(invoices.json["data"]["summary"]["total_invoices"], 1);

    // A member does not see the admin's money rows, and prices are hidden in replies.
    let bob_expenses = w
        .bob
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "expenses", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}}),
        )
        .await;
    assert_eq!(bob_expenses.status, 200, "{}", bob_expenses.json);
    assert_eq!(
        bob_expenses.json["data"]["data"].as_array().unwrap().len(),
        0
    );
}

#[tokio::test]
async fn time_entries_filter_by_unpaid_and_custom_field() {
    let w = world().await;
    let preview = |filters: Value| {
        let admin = w.admin.clone();
        async move {
            admin
                .post(
                    &format!("{BASE}/preview"),
                    json!({"config": {"data_source": "time_entries", "filters": filters}}),
                )
                .await
        }
    };
    // Unpaid: billable, unfinished none, not paid; the non-billable entry is left out.
    let unpaid =
        preview(json!({"start_date": "2026-03-01", "end_date": "2026-03-04", "unpaid_only": true}))
            .await;
    assert_eq!(unpaid.status, 200, "{}", unpaid.json);
    let rows = unpaid.json["data"]["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["billable"] == true));
    assert_eq!(unpaid.json["data"]["summary"]["unpaid_only"], true);
    let by_client = &unpaid.json["data"]["summary"]["by_client"];
    assert_eq!(by_client["Acme"]["hours"], json!(2));
    assert_eq!(by_client["Beta"]["hours"], json!(1.5));
    assert_eq!(
        rows.iter().find(|r| r["client"] == "Acme").unwrap()["salesman"],
        "MM"
    );

    // Custom field filter is case-insensitive and keeps only matching clients.
    let filtered = preview(json!({
        "start_date": "2026-03-01", "end_date": "2026-03-04",
        "custom_field_filter": {"salesman": "mm"}
    }))
    .await;
    assert_eq!(filtered.status, 200, "{}", filtered.json);
    let rows = filtered.json["data"]["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["client"] == "Acme"));
    assert_eq!(filtered.json["data"]["summary"]["total_entries"], 2);
    assert_eq!(filtered.json["data"]["summary"]["total_hours"], json!(3));

    // A member sees only their own entries on the plain path.
    let own = w
        .bob
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "time_entries", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}}),
        )
        .await;
    assert_eq!(own.status, 200, "{}", own.json);
    assert_eq!(own.json["data"]["data"].as_array().unwrap().len(), 1);
    assert_eq!(own.json["data"]["data"][0]["user"], w.bob.username);
}

#[tokio::test]
async fn iterative_reports_split_by_custom_field_value() {
    let w = world().await;
    let saved = w
        .admin
        .post(
            &format!("{BASE}/save"),
            json!({
                "name": "By salesman",
                "config": {"data_source": "time_entries", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}},
                "iterative_report_generation": true,
                "iterative_custom_field_name": "salesman"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let id = saved.json["view_id"].as_i64().unwrap();
    let view = w.admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(view.status, 200, "{}", view.json);
    let iterative = &view.json["iterative"];
    assert_eq!(iterative["custom_field_name"], "salesman");
    assert_eq!(iterative["reports"]["MM"]["summary"]["total_entries"], 2);
    assert_eq!(
        iterative["reports"]["MM"]["summary"]["total_hours"],
        json!(3)
    );
    assert_eq!(iterative["reports"]["PB"]["summary"]["total_entries"], 1);
    assert_eq!(
        iterative["reports"]["PB"]["summary"]["total_hours"],
        json!(1.5)
    );
    assert_eq!(iterative["reports"]["PB"]["data"][0]["client"], "Beta");
}

#[tokio::test]
async fn share_links_open_publicly_check_password_and_obey_the_makers_rights() {
    let w = world().await;
    let saved = w
        .admin
        .post(
            &format!("{BASE}/save"),
            json!({
                "name": "Shared March",
                "config": {"data_source": "time_entries", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}
            }),
        )
        .await;
    let id = saved.json["view_id"].as_i64().unwrap();
    // An unknown expiry is refused; another person cannot share my view.
    assert_eq!(
        w.admin
            .post(&format!("{BASE}/{id}/share"), json!({"expiry": "1y"}))
            .await
            .status,
        400
    );
    assert_eq!(
        w.bob
            .post(&format!("{BASE}/{id}/share"), json!({"expiry": "7d"}))
            .await
            .status,
        404
    );

    let share = w
        .admin
        .post(
            &format!("{BASE}/{id}/share"),
            json!({"expiry": "7d", "password": "open-sesame"}),
        )
        .await;
    assert_eq!(share.status, 201, "{}", share.json);
    assert_eq!(share.json["success"], true);
    let token = share.json["link"]["token"].as_str().unwrap().to_owned();
    assert_eq!(share.json["link"]["requires_password"], true);
    assert_eq!(share.json["link"]["is_active"], true);
    assert!(share.json["link"]["expires_at"].is_string());
    assert!(share.json["url"].as_str().unwrap().contains(&token));
    let link_id = w
        .app
        .read({
            let token = token.clone();
            move |r| {
                Ok(r.query_row(
                    "SELECT id FROM shared_report_links WHERE token = ?1",
                    [&token],
                    |x| x.get::<_, i64>(0),
                )?)
            }
        })
        .await;

    let anon = w.app.anonymous();
    let meta = anon.get(&format!("/api/v1/reports/shared/{token}")).await;
    assert_eq!(meta.status, 200, "{}", meta.json);
    assert_eq!(meta.json["report_name"], "Shared March");
    assert_eq!(meta.json["requires_password"], true);

    // Without the password (and without the cookie) the data is closed.
    let closed = anon
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(closed.status, 403, "{}", closed.json);
    let wrong = anon
        .post(
            &format!("/api/v1/reports/shared/{token}/verify"),
            json!({"password": "wrong"}),
        )
        .await;
    assert_eq!(wrong.status, 403, "{}", wrong.json);

    let opened = anon
        .post(
            &format!("/api/v1/reports/shared/{token}/verify"),
            json!({"password": "open-sesame"}),
        )
        .await;
    assert_eq!(opened.status, 200, "{}", opened.json);
    assert_eq!(opened.json["success"], true);
    let header = opened.headers.get("set-cookie").unwrap().to_str().unwrap();
    let cookie = header.split(';').next().unwrap().to_owned();
    assert!(cookie.starts_with(&format!("twb_share_{link_id}=")));
    let reader = anon.clone().with_header("cookie", cookie.clone());
    let data = reader
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(data.status, 200, "{}", data.json);
    assert_eq!(data.json["summary"]["total_entries"], 3);
    assert_eq!(data.json["summary"]["total_hours"], json!(4.5));
    // The look was counted.
    let views = w
        .app
        .read({
            let token = token.clone();
            move |r| {
                Ok(r.query_row(
                    "SELECT view_count FROM shared_report_links WHERE token = ?1",
                    [&token],
                    |x| x.get::<_, i64>(0),
                )?)
            }
        })
        .await;
    assert_eq!(views, 1);

    // Obey the maker's rights at the moment of looking: when the admin becomes a plain
    // user, the same link shows only that person's own entries.
    let admin_id = w.admin_id;
    w.app
        .write(move |tx| {
            tx.execute("DELETE FROM user_roles WHERE user_id = ?1", [admin_id])?;
            tx.execute("UPDATE users SET role = 'user' WHERE id = ?1", [admin_id])?;
            Ok(())
        })
        .await;
    let limited = reader
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(limited.status, 200, "{}", limited.json);
    assert_eq!(limited.json["summary"]["total_entries"], 2);
    assert!(
        limited.json["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["user"] != w.bob.username)
    );

    // Taken back: the link no longer opens.
    let revoke = w.admin.delete(&format!("{BASE}/{id}/share/{token}")).await;
    assert_eq!(revoke.status, 200, "{}", revoke.json);
    assert_eq!(revoke.json["message"], "Share link revoked successfully");
    let after = reader
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(after.status, 404, "{}", after.json);
    assert_eq!(after.json["error"], "Link has been revoked");

    // Ends by date: a new link that runs out.
    let share2 = w
        .admin
        .post(&format!("{BASE}/{id}/share"), json!({"expiry": "7d"}))
        .await;
    let token2 = share2.json["link"]["token"].as_str().unwrap().to_owned();
    let open2 = anon
        .get(&format!("/api/v1/reports/shared/{token2}/data"))
        .await;
    assert_eq!(open2.status, 200, "{}", open2.json);
    w.app.set_now("2026-03-12T10:00:00Z");
    let expired = anon
        .get(&format!("/api/v1/reports/shared/{token2}/data"))
        .await;
    assert_eq!(expired.status, 404, "{}", expired.json);
    assert_eq!(expired.json["error"], "Link has expired");
}

#[tokio::test]
async fn the_older_report_config_service_groups_formats_and_summarises() {
    let w = world().await;
    let admin_id = w.admin_id;
    let config_id = w
        .app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO custom_report_configs (name, owner_id, report_type, builder_config,
                     scope, is_active, created_at, updated_at)
                 VALUES ('Time by project', ?1, 'time', ?2, 'private', 1, ?3, ?3)",
                twb_core::rusqlite::params![
                    admin_id,
                    r#"{"columns":["project_name","user_name","work_date","duration_hours"],"groupings":["project","date"]}"#,
                    now
                ],
            )?;
            let active = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO custom_report_configs (name, owner_id, report_type, builder_config,
                     scope, is_active, created_at, updated_at)
                 VALUES ('Old', ?1, 'time', '{}', 'private', 0, ?2, ?2)",
                twb_core::rusqlite::params![admin_id, now],
            )?;
            Ok(active)
        })
        .await;
    let report = w
        .app
        .read(move |r| {
            twb_ownreports::store::build_report(
                r,
                config_id,
                &json!({"start_date": "2026-03-01", "end_date": "2026-03-04"}),
            )
        })
        .await;
    assert_eq!(report["summary"]["total_entries"], 3);
    assert_eq!(report["summary"]["total_hours"], json!(4.5));
    assert_eq!(report["summary"]["billable_hours"], json!(3.5));
    assert_eq!(report["summary"]["non_billable_hours"], json!(1));
    assert_eq!(report["columns"].as_array().unwrap().len(), 4);
    assert_eq!(report["groupings"][0], "project");
    assert_eq!(report["data"].as_array().unwrap().len(), 3);
    let first = &report["data"][0];
    assert!(first.get("project_name").is_some());
    assert!(first.get("user_name").is_some());
    assert!(first.get("duration_hours").is_some());
    assert!(first.get("notes").is_none());

    // An inactive configuration gives the old error object.
    let inactive = w
        .app
        .read(move |r| twb_ownreports::store::build_report(r, config_id + 1, &json!({})))
        .await;
    assert_eq!(inactive["error"], "Report configuration is inactive");

    // The combined report has the three parts.
    let combined_id = w
        .app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO custom_report_configs (name, owner_id, report_type, builder_config,
                     scope, is_active, created_at, updated_at)
                 VALUES ('Combined', ?1, 'combined', '{}', 'private', 1, ?2, ?2)",
                twb_core::rusqlite::params![admin_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let combined = w
        .app
        .read(move |r| {
            twb_ownreports::store::build_report(
                r,
                combined_id,
                &json!({"start_date": "2026-03-01", "end_date": "2026-03-04"}),
            )
        })
        .await;
    assert_eq!(combined["time"]["summary"]["total_entries"], 3);
    assert_eq!(combined["invoices"]["summary"]["total_invoices"], 1);
    assert_eq!(combined["expenses"]["summary"]["total_expenses"], 1);
}

#[tokio::test]
async fn wrong_input_is_refused() {
    let w = world().await;
    let (status, body) = save_view(&w.admin, json!({"name": " ", "config": {}})).await;
    assert_eq!(status, 400, "{body}");
    assert!(body["fields"]["name"].is_string());
    let (status, body) = save_view(
        &w.admin,
        json!({"name": "Good", "scope": "world", "config": {}}),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    let (status, body) = save_view(
        &w.admin,
        json!({"name": "Good", "config": ["not", "an", "object"]}),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    let preview = w
        .admin
        .post(
            &format!("{BASE}/preview"),
            json!({"config": "not an object"}),
        )
        .await;
    assert_eq!(preview.status, 400, "{}", preview.json);
    // An unknown data source gives an empty report as before, not a crash.
    let empty = w
        .admin
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "tasks"}}),
        )
        .await;
    assert_eq!(empty.status, 200, "{}", empty.json);
    assert_eq!(empty.json["data"]["data"].as_array().unwrap().len(), 0);
    assert_eq!(w.admin.get(&format!("{BASE}/99999")).await.status, 404);
    assert_eq!(w.admin.delete(&format!("{BASE}/99999")).await.status, 404);
    // A member without sign-in gets 401.
    let anon = w.app.anonymous();
    assert_eq!(anon.get(&format!("{BASE}/saved")).await.status, 401);
    // API key scopes: a read key can list, not save.
    let read_key = w.app.api_key(&w.admin, &["read:reports"]).await;
    assert_eq!(read_key.get(&format!("{BASE}/saved")).await.status, 200);
    let write = read_key
        .post(
            &format!("{BASE}/save"),
            json!({"name": "Nope", "config": {}}),
        )
        .await;
    assert_eq!(write.status, 403, "{}", write.json);
}

#[tokio::test]
async fn hidden_prices_are_null_for_a_member() {
    let w = world().await;
    let bob_id = w.bob_id;
    let p2 = w.p2;
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO expenses (user_id, project_id, client_id, title, category, amount,
                     tax_amount, currency_code, status, expense_date, created_at, updated_at)
                 VALUES (?1, ?2, (SELECT client_id FROM projects WHERE id = ?2), 'Mine', 'office',
                     ?3, 0, 'EUR', 'approved', '2026-03-03', ?4, ?4)",
                twb_core::rusqlite::params![bob_id, p2, twb_core::Dec4::parse("5")?, now],
            )?;
            Ok(())
        })
        .await;
    let reply = w
        .bob
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "expenses", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let row = &reply.json["data"]["data"][0];
    assert_eq!(row["title"], "Mine");
    assert!(row["amount"].is_null());
    assert!(row["total_amount"].is_null());
    assert!(reply.json["data"]["summary"]["total_amount"].is_null());
    // The same report for the admin shows the numbers.
    let admin = w
        .admin
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "expenses", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}}),
        )
        .await;
    let rows = admin.json["data"]["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(admin.json["data"]["summary"]["total_amount"], json!(17));
}

#[tokio::test]
async fn a_signed_in_guest_sees_a_shared_link_exactly_as_a_guest_without_a_session() {
    let w = world().await;
    let saved = w
        .admin
        .post(
            &format!("{BASE}/save"),
            json!({
                "name": "Shared costs",
                "config": {"data_source": "expenses", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-04"}}
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let id = saved.json["view_id"].as_i64().unwrap();
    let share = w
        .admin
        .post(&format!("{BASE}/{id}/share"), json!({"expiry": "never"}))
        .await;
    assert_eq!(share.status, 201, "{}", share.json);
    let token = share.json["link"]["token"].as_str().unwrap().to_owned();

    let anon = w.app.anonymous();
    let guest = anon
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(guest.status, 200, "{}", guest.json);
    assert_eq!(guest.json["summary"]["total_amount"], json!(12));
    assert_eq!(guest.json["data"][0]["amount"], json!(10));
    assert_eq!(guest.json["data"][0]["total_amount"], json!(12));

    // A signed-in person who may not see prices gets the same report, not null prices.
    let member = w
        .bob
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(member.status, 200, "{}", member.json);
    assert_eq!(member.json, guest.json);
    // The old path too, and the metadata.
    let old_path = w
        .bob
        .get(&format!("/api/reports/shared/{token}/data"))
        .await;
    assert_eq!(old_path.status, 200, "{}", old_path.json);
    assert_eq!(old_path.json, guest.json);
    let meta_guest = anon.get(&format!("/api/v1/reports/shared/{token}")).await;
    let meta_member = w.bob.get(&format!("/api/v1/reports/shared/{token}")).await;
    assert_eq!(meta_member.json, meta_guest.json);
    // A signed-in person who may see prices gets the same too.
    let admin = w
        .admin
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(admin.status, 200, "{}", admin.json);
    assert_eq!(admin.json, guest.json);
}

#[tokio::test]
async fn projects_preview_uses_the_members_scope_and_time_rights() {
    let w = world().await;
    let reply = w
        .bob
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "projects"}}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["data"]["data"], json!([]));
    // The administrator still sees every project and all hours.
    let admin = w
        .admin
        .post(
            &format!("{BASE}/preview"),
            json!({"config": {"data_source": "projects"}}),
        )
        .await;
    assert_eq!(admin.status, 200, "{}", admin.json);
    let rows = admin.json["data"]["data"].as_array().cloned().unwrap();
    assert_eq!(rows.len(), 2);
    let website = rows.iter().find(|r| r["name"] == "Website").unwrap();
    assert_eq!(website["total_hours"], json!(3));
}

#[tokio::test]
async fn a_share_link_shows_prices_only_when_its_maker_may_see_prices() {
    let w = world().await;
    let bob_id = w.bob_id;
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO expenses (user_id, project_id, client_id, title, category, amount, tax_amount,
                     currency_code, status, expense_date, created_at, updated_at)
                 VALUES (?1, ?2, (SELECT client_id FROM projects WHERE id = ?2), 'Bob paper', 'office', ?3, 0,
                     'EUR', 'approved', '2026-03-03', ?4, ?4)",
                twb_core::rusqlite::params![bob_id, w.p1, twb_core::Dec4::parse("10")?, now],
            )?;
            Ok(())
        })
        .await;
    let saved = save_view(
        &w.bob,
        json!({
            "name": "Bob expenses",
            "config": {"data_source": "expenses", "filters": {"start_date": "2026-03-01", "end_date": "2026-03-05"}}
        }),
    )
    .await;
    assert_eq!(saved.0, 200, "{}", saved.1);
    let view_id = saved.1["view_id"].as_i64().expect("view id");
    let own = w.bob.get(&format!("{BASE}/{view_id}/data")).await;
    assert_eq!(own.status, 200, "{}", own.json);
    assert_eq!(own.json["data"][0]["amount"], Value::Null);
    let share = w
        .bob
        .post(
            &format!("{BASE}/{view_id}/share"),
            json!({"expiry": "never"}),
        )
        .await;
    assert_eq!(share.status, 201, "{}", share.json);
    let token = share.json["link"]["token"]
        .as_str()
        .expect("token")
        .to_owned();
    let anon = w
        .app
        .anonymous()
        .get(&format!("/api/v1/reports/shared/{token}/data"))
        .await;
    assert_eq!(anon.status, 200, "{}", anon.json);
    assert_eq!(anon.json["data"][0]["amount"], Value::Null);
    assert_eq!(anon.json["summary"]["total_amount"], Value::Null);
    // The maker's own scope: bob has no created projects, so a projects view is empty too.
    let projects = save_view(
        &w.bob,
        json!({"name": "Bob projects", "config": {"data_source": "projects"}}),
    )
    .await;
    assert_eq!(projects.0, 200, "{}", projects.1);
    let projects_id = projects.1["view_id"].as_i64().unwrap();
    let share_projects = w
        .bob
        .post(
            &format!("{BASE}/{projects_id}/share"),
            json!({"expiry": "never"}),
        )
        .await;
    let token2 = share_projects.json["link"]["token"].as_str().unwrap();
    let anon2 = w
        .app
        .anonymous()
        .get(&format!("/api/v1/reports/shared/{token2}/data"))
        .await;
    assert_eq!(anon2.status, 200, "{}", anon2.json);
    assert_eq!(anon2.json["data"], json!([]));
}
