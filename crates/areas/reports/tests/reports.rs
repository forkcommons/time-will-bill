use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/reports";

struct World {
    app: TestApp,
    admin: Client,
    bob: Client,
    admin_id: i64,
    bob_id: i64,
    p3: i64,
}

async fn world() -> World {
    let app = TestApp::new(vec![twb_reports::area(), twb_timerules::area()]).await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    let (c1, c2, c3, p1, p2, p3, task1) = app
        .write(move |tx| {
            let now = tx.now();
            let insert_client = |name: &str| -> twb_core::Result<i64> {
                tx.execute(
                    "INSERT INTO clients (name, status, created_at, updated_at) VALUES (?1, 'active', ?2, ?2)",
                    twb_core::rusqlite::params![name, now],
                )?;
                Ok(tx.last_insert_rowid())
            };
            let c1 = insert_client("Acme")?;
            let c2 = insert_client("Beta")?;
            let c3 = insert_client("Gamma")?;
            let insert_project = |name: &str, client: i64, rate: &str| -> twb_core::Result<i64> {
                tx.execute(
                    "INSERT INTO projects (name, client_id, hourly_rate, billable, status, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 1, 'active', ?4, ?4)",
                    twb_core::rusqlite::params![name, client, twb_core::Dec4::parse(rate)?, now],
                )?;
                Ok(tx.last_insert_rowid())
            };
            let p1 = insert_project("Website", c1, "100")?;
            let p2 = insert_project("Report", c2, "50")?;
            let p3 = insert_project("Profit Work", c3, "100")?;
            // The project of Beta is billed in USD (shown beside EUR, never added to it).
            tx.execute(
                "INSERT INTO price_currencies (project_id, currency_code) VALUES (?1, 'USD')",
                [p2],
            )?;
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, estimated_hours, created_by, created_at,
                     updated_at, completed_at)
                 VALUES (?1, 'Design', 'done', 'medium', ?2, ?3, ?4, ?4, '2026-03-03T10:00:00Z')",
                twb_core::rusqlite::params![p1, twb_core::Dec4::parse("4")?, admin_id, now],
            )?;
            let task1 = tx.last_insert_rowid();
            Ok((c1, c2, c3, p1, p2, p3, task1))
        })
        .await;
    let (c1, c2, c3) = (c1, c2, c3);
    let work = |user: i64,
                project: i64,
                task: Option<i64>,
                date: &str,
                hours: &str,
                billable: bool,
                rate: &str,
                cost: &str| {
        let app = &app;
        let hours = hours.to_owned();
        let rate = rate.to_owned();
        let cost = cost.to_owned();
        let date = date.to_owned();
        async move {
            app.write(move |tx| {
                let now = tx.now();
                let seconds = (twb_core::Dec4::parse(&hours)?.raw() * 3600) / 10_000;
                let start = format!("{date}T09:00:00Z");
                let end = format!("{date}T10:00:00Z");
                tx.execute(
                    "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                         duration_seconds, billable, billable_rate, cost_rate, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
                    twb_core::rusqlite::params![
                        user,
                        project,
                        task,
                        date,
                        start,
                        end,
                        seconds,
                        billable,
                        twb_core::Dec4::parse(&rate)?,
                        twb_core::Dec4::parse(&cost)?,
                        now
                    ],
                )?;
                Ok(())
            })
            .await;
        }
    };
    work(
        admin_id,
        p1,
        Some(task1),
        "2026-03-02",
        "2",
        true,
        "100",
        "40",
    )
    .await;
    work(admin_id, p1, None, "2026-03-03", "1", false, "100", "40").await;
    work(
        bob_id,
        p1,
        Some(task1),
        "2026-03-03",
        "1.5",
        true,
        "120",
        "20",
    )
    .await;
    work(admin_id, p2, None, "2026-03-04", "1", true, "50", "40").await;
    work(admin_id, p3, None, "2026-03-04", "2", true, "100", "40").await;
    work(admin_id, p3, None, "2026-03-04", "1", false, "100", "40").await;

    app.write(move |tx| {
        let now = tx.now();
        let (c1, c2, c3) = (c1, c2, c3);
        // Profit work: 2 billable h at 100, 1 non-billable h at cost 40; expense 50 + 10 tax; cost 25.
        tx.execute(
            "INSERT INTO expenses (user_id, project_id, title, category, amount, tax_amount, expense_date, status,
                 created_at, updated_at)
             VALUES (?1, ?2, 'Taxi', 'travel', ?3, ?4, '2026-03-04', 'pending', ?5, ?5)",
            twb_core::rusqlite::params![
                admin_id,
                p3,
                twb_core::Dec4::parse("50")?,
                twb_core::Dec4::parse("10")?,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO project_costs (project_id, user_id, description, category, amount, billable, cost_date,
                 created_at, updated_at)
             VALUES (?1, ?2, 'Hosting', 'software', ?3, 0, '2026-03-04', ?4, ?4)",
            twb_core::rusqlite::params![p3, admin_id, twb_core::Dec4::parse("25")?, now],
        )?;
        let insert_invoice = |number: &str,
                               client: i64,
                               client_name: &str,
                               project: Option<i64>,
                               issue: &str,
                               due: &str,
                               status: &str,
                               total: &str,
                               currency: &str,
                               paid: &str|
         -> twb_core::Result<i64> {
            tx.execute(
                "INSERT INTO invoices (invoice_number, project_id, client_name, client_id, issue_date, due_date,
                     status, total_amount, currency_code, amount_paid, payment_status, created_by, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
                twb_core::rusqlite::params![
                    number,
                    project,
                    client_name,
                    client,
                    issue,
                    due,
                    status,
                    twb_core::Dec4::parse(total)?,
                    currency,
                    twb_core::Dec4::parse(paid)?,
                    if twb_core::Dec4::parse(paid)? > twb_core::Dec4::ZERO {
                        "partially_paid"
                    } else {
                        "unpaid"
                    },
                    admin_id,
                    now
                ],
            )?;
            Ok(tx.last_insert_rowid())
        };
        let inv1 = insert_invoice("INV-1", c1, "Acme", Some(p1), "2026-01-01", "2026-02-25", "sent", "200", "EUR", "0")?;
        let inv2 = insert_invoice("INV-2", c1, "Acme", Some(p1), "2026-01-01", "2025-11-20", "sent", "100.50", "EUR", "40")?;
        let inv3 = insert_invoice("INV-3", c2, "Beta", Some(p2), "2026-02-01", "2026-03-20", "sent", "75", "USD", "0")?;
        // A draft and a cancelled bill do not count; a fully paid bill owes nothing.
        let _draft = insert_invoice("INV-4", c1, "Acme", Some(p1), "2026-01-01", "2026-01-15", "draft", "500", "EUR", "0")?;
        let _cancelled = insert_invoice("INV-5", c1, "Acme", Some(p1), "2026-01-01", "2026-01-15", "cancelled", "700", "EUR", "0")?;
        let inv_paid = insert_invoice("INV-6", c3, "Gamma", Some(p3), "2026-03-01", "2026-04-01", "paid", "150", "EUR", "150")?;
        tx.execute(
            "INSERT INTO payments (invoice_id, amount, payment_date, method, status, created_at, updated_at)
             VALUES (?1, ?2, '2026-02-01', 'bank_transfer', 'completed', ?3, ?3)",
            twb_core::rusqlite::params![inv2, twb_core::Dec4::parse("40")?, now],
        )?;
        tx.execute(
            "INSERT INTO payments (invoice_id, amount, payment_date, method, status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04', 'bank_transfer', 'completed', ?3, ?3)",
            twb_core::rusqlite::params![inv_paid, twb_core::Dec4::parse("150")?, now],
        )?;
        let _ = (inv1, inv3);
        Ok(())
    })
    .await;
    World {
        app,
        admin,
        bob,
        admin_id,
        bob_id,
        p3,
    }
}

fn array_of(v: &Value, key: &str) -> Vec<Value> {
    v[key].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn time_report_groups_by_client_project_task_and_person_with_saved_prices() {
    let w = world().await;
    let reply = w
        .admin
        .get(&format!(
            "{BASE}/time?start_date=2026-03-01&end_date=2026-03-04&group_by=project"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let rows = array_of(&reply.json, "rows");
    let website = rows
        .iter()
        .find(|r| r["name"] == "Website")
        .expect("Website row");
    assert_eq!(website["currency"], "EUR");
    assert_eq!(website["total_hours"], json!(4.5));
    assert_eq!(website["billable_hours"], json!(3.5));
    assert_eq!(website["non_billable_hours"], json!(1));
    assert_eq!(website["billable_amount"], json!(380));
    assert_eq!(website["entry_count"], 3);
    let report = rows
        .iter()
        .find(|r| r["name"] == "Report")
        .expect("Report row");
    assert_eq!(report["currency"], "USD");
    assert_eq!(report["billable_amount"], json!(50));
    let profit = rows
        .iter()
        .find(|r| r["name"] == "Profit Work")
        .expect("Profit row");
    assert_eq!(profit["total_hours"], json!(3));
    assert_eq!(profit["billable_hours"], json!(2));
    assert_eq!(profit["billable_amount"], json!(200));
    // Amounts in two currencies stand side by side; they are never added together.
    assert_eq!(reply.json["total_hours"], json!(8.5));
    assert_eq!(reply.json["billable_hours"], json!(6.5));
    let totals = array_of(&reply.json, "totals");
    assert_eq!(totals.len(), 2);
    let eur = totals.iter().find(|t| t["currency"] == "EUR").unwrap();
    assert_eq!(eur["billable_amount"], json!(580));
    let usd = totals.iter().find(|t| t["currency"] == "USD").unwrap();
    assert_eq!(usd["billable_amount"], json!(50));

    // By client, one row for Acme.
    let by_client = w
        .admin
        .get(&format!(
            "{BASE}/time?start_date=2026-03-01&end_date=2026-03-04&group_by=client&client_id=1"
        ))
        .await;
    assert_eq!(by_client.status, 200, "{}", by_client.json);
    assert_eq!(by_client.json["rows"][0]["name"], "Acme");
    assert_eq!(by_client.json["rows"][0]["total_hours"], json!(4.5));

    // By task: the Design task has 3.5 h at 380; the entries without a task have 5 h.
    let by_task = w
        .admin
        .get(&format!(
            "{BASE}/time?start_date=2026-03-01&end_date=2026-03-04&group_by=task"
        ))
        .await;
    let task = array_of(&by_task.json, "rows")
        .into_iter()
        .find(|r| r["name"] == "Design")
        .unwrap();
    assert_eq!(task["total_hours"], json!(3.5));
    assert_eq!(task["billable_amount"], json!(380));
    assert!(
        array_of(&by_task.json, "rows")
            .iter()
            .any(|r| r["name"] == "No task")
    );

    // By person: the admin has 7 h in two currencies (EUR 400, USD 50); Bob 1.5 h for 180 EUR.
    let by_person = w
        .admin
        .get(&format!(
            "{BASE}/time?start_date=2026-03-01&end_date=2026-03-04&group_by=person"
        ))
        .await;
    let people = array_of(&by_person.json, "rows");
    assert_eq!(people.len(), 3);
    assert!(
        people
            .iter()
            .any(|r| r["currency"] == "USD" && r["billable_amount"] == json!(50))
    );
    assert!(
        people
            .iter()
            .any(|r| r["currency"] == "EUR" && r["billable_amount"] == json!(400))
    );
    assert!(
        people
            .iter()
            .any(|r| r["total_hours"] == json!(1.5) && r["billable_amount"] == json!(180))
    );

    // A wrong group or a wrong date is refused.
    assert_eq!(
        w.admin
            .get(&format!("{BASE}/time?group_by=planet"))
            .await
            .status,
        400
    );
    assert_eq!(
        w.admin
            .get(&format!("{BASE}/time?start_date=never"))
            .await
            .status,
        400
    );
    assert_eq!(
        w.admin
            .get(&format!(
                "{BASE}/time?start_date=2026-03-05&end_date=2026-03-01"
            ))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn a_person_sees_only_their_own_time_in_the_time_and_unpaid_reports() {
    let w = world().await;
    let reply = w
        .bob
        .get(&format!(
            "{BASE}/time?start_date=2026-03-01&end_date=2026-03-04&group_by=person"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let rows = array_of(&reply.json, "rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["total_hours"], json!(1.5));
    // Bob may not see prices, so the amount is null in his reply.
    assert_eq!(rows[0]["billable_amount"], Value::Null);
    assert_eq!(reply.json["entry_count"], 1);

    let other = w
        .bob
        .get(&format!(
            "{BASE}/time?group_by=person&user_id={}",
            w.admin_id
        ))
        .await;
    assert_eq!(other.status, 403, "{}", other.json);

    let unpaid = w
        .bob
        .get(&format!(
            "{BASE}/unpaid-hours?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(unpaid.status, 200, "{}", unpaid.json);
    assert_eq!(unpaid.json["summary"]["total_unpaid_hours"], json!(1.5));
    assert_eq!(
        unpaid.json["summary"]["total_estimated_amount"],
        Value::Null
    );
    assert_eq!(unpaid.json["client_data"][0]["client_name"], "Acme");

    let entries = w
        .bob
        .get(&format!(
            "{BASE}/time-entries?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(entries.status, 200, "{}", entries.json);
    assert_eq!(entries.json["total"], 1);
    assert_eq!(entries.json["items"][0]["user_id"], w.bob_id);

    let project = w
        .bob
        .get(&format!(
            "{BASE}/project?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(project.json["projects_data"].as_array().unwrap().len(), 1);
    assert_eq!(
        project.json["projects_data"][0]["billable_amount"],
        Value::Null
    );
    assert_eq!(
        w.bob
            .get(&format!(
                "{BASE}/project?start_date=2026-03-01&end_date=2026-03-04&user_id={}",
                w.admin_id
            ))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn uninvoiced_lists_work_not_on_a_bill_and_leaves_out_paid_and_fixed_fee_work() {
    let w = world().await;
    let reply = w
        .admin
        .get(&format!(
            "{BASE}/uninvoiced?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["total_hours"], json!(6.5));
    assert_eq!(reply.json["total_amount"], json!(630));
    assert_eq!(reply.json["entries"].as_array().unwrap().len(), 4);
    let projects = array_of(&reply.json, "projects");
    assert_eq!(projects.len(), 3);
    let website = projects
        .iter()
        .find(|p| p["project_name"] == "Website")
        .unwrap();
    assert_eq!(website["hours"], json!(3.5));
    assert_eq!(website["amount"], json!(380));
    assert_eq!(website["entry_count"], 2);

    // A fixed fee project and an entry already paid are not unbilled work.
    let fixed_entry = w
        .app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO projects (name, client_id, is_fixed_fee, billable, status, created_at, updated_at)
                 VALUES ('Retainer', 1, 1, 1, 'active', ?1, ?1)",
                [now],
            )?;
            let pid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                     billable, billable_rate, cost_rate, created_at, updated_at)
                 VALUES (?1, ?2, '2026-03-02', '2026-03-02T09:00:00Z', '2026-03-02T10:00:00Z', 3600, 1, 1000000, 400000, ?3, ?3)",
                twb_core::rusqlite::params![w.admin_id, pid, now],
            )?;
            let fixed = tx.last_insert_rowid();
            tx.execute(
                "UPDATE time_entries SET paid = 1 WHERE user_id = ?1 AND project_id = ?2 AND paid = 0",
                twb_core::rusqlite::params![w.admin_id, w.p3],
            )?;
            Ok(fixed)
        })
        .await;
    let _ = fixed_entry;
    let after = w
        .admin
        .get(&format!(
            "{BASE}/uninvoiced?start_date=2026-03-01&end_date=2026-03-31"
        ))
        .await;
    // Website (380) and Report (50) are still unbilled; Profit Work is paid and Retainer is a fixed fee.
    assert_eq!(after.json["total_amount"], json!(430), "{}", after.json);
    let website_only = array_of(&after.json, "projects");
    assert!(website_only.iter().all(|p| p["project_name"] != "Retainer"));

    // With a client filter the amounts are only that client's.
    let acme = w
        .admin
        .get(&format!(
            "{BASE}/uninvoiced?start_date=2026-03-01&end_date=2026-03-04&client_id=1"
        ))
        .await;
    assert_eq!(acme.json["total_amount"], json!(380));

    // Old /api/v1/reports/unbilled keeps its fields and is admin only.
    let old = w
        .admin
        .get("/api/v1/reports/unbilled?start_date=2026-03-01&end_date=2026-03-04")
        .await;
    assert_eq!(old.status, 200, "{}", old.json);
    assert_eq!(old.json["total_amount"], json!(430));
    assert!(old.json["projects"][0]["entry_ids"].is_array());
    assert_eq!(old.json["pending_approval_entry_ids"], json!([]));
    assert_eq!(
        w.bob
            .get("/api/v1/reports/unbilled?start_date=2026-03-01&end_date=2026-03-04")
            .await
            .status,
        403
    );
    assert_eq!(
        w.bob
            .get(&format!(
                "{BASE}/uninvoiced?start_date=2026-03-01&end_date=2026-03-04"
            ))
            .await
            .status,
        403
    );

    // New plan line 78 needs the uninvoiced permission; a report reader sees the work.
    let reader = w.app.with_permissions(&["view_all_reports"]).await;
    let seen = reader
        .get(&format!(
            "{BASE}/uninvoiced?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["total_hours"], json!(4.5));
    assert_eq!(seen.json["total_amount"], Value::Null);
}

#[tokio::test]
async fn receivables_aging_puts_open_bills_into_their_buckets_on_any_date_and_currency() {
    let w = world().await;
    let reply = w
        .admin
        .get(&format!("{BASE}/receivables?as_of=2026-03-04"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let rows = array_of(&reply.json, "rows");
    assert_eq!(rows.len(), 2, "{}", reply.json);
    let acme = rows
        .iter()
        .find(|r| r["client_name"] == "Acme")
        .expect("Acme");
    assert_eq!(acme["currency"], "EUR");
    assert_eq!(acme["days_1_30_amount"], json!(200));
    assert_eq!(acme["over_90_amount"], json!(60.5));
    assert_eq!(acme["days_31_60_amount"], json!(0));
    assert_eq!(acme["total_open_amount"], json!(260.5));
    assert_eq!(acme["invoice_count"], 2);
    let beta = rows
        .iter()
        .find(|r| r["client_name"] == "Beta")
        .expect("Beta");
    assert_eq!(beta["currency"], "USD");
    assert_eq!(beta["not_due_amount"], json!(75));
    assert_eq!(beta["total_open_amount"], json!(75));
    // Two currencies: there is no one total.
    assert_eq!(reply.json["total_open_amount"], Value::Null);
    let totals = array_of(&reply.json, "totals");
    assert_eq!(totals.len(), 2);
    assert_eq!(
        totals.iter().find(|t| t["currency"] == "EUR").unwrap()["total_open_amount"],
        json!(260.5)
    );
    assert_eq!(
        totals.iter().find(|t| t["currency"] == "USD").unwrap()["total_open_amount"],
        json!(75)
    );
    assert_eq!(reply.json["currencies"], json!(["EUR", "USD"]));

    // On another date the buckets move: on 1 February both Acme bills are not yet late (INV-2 is 73 days old).
    let earlier = w
        .admin
        .get(&format!("{BASE}/receivables?as_of=2026-02-01"))
        .await;
    assert_eq!(earlier.status, 200, "{}", earlier.json);
    let rows = array_of(&earlier.json, "rows");
    let acme = rows.iter().find(|r| r["client_name"] == "Acme").unwrap();
    assert_eq!(acme["not_due_amount"], json!(200));
    assert_eq!(acme["days_61_90_amount"], json!(60.5));
    assert_eq!(acme["over_90_amount"], json!(0));
    assert_eq!(acme["total_open_amount"], json!(260.5));

    // On 1 January only INV-1 (issued that day) exists; INV-3 starts in February.
    let january = w
        .admin
        .get(&format!("{BASE}/receivables?as_of=2026-01-01"))
        .await;
    assert_eq!(january.json["rows"][0]["client_name"], "Acme");
    assert_eq!(january.json["rows"][0]["total_open_amount"], json!(300.5));
    assert_eq!(january.json["total_open_amount"], json!(300.5));

    // Client filter.
    let beta_only = w
        .admin
        .get(&format!("{BASE}/receivables?as_of=2026-03-04&client_id=2"))
        .await;
    assert_eq!(array_of(&beta_only.json, "rows").len(), 1);
    assert_eq!(beta_only.json["rows"][0]["client_name"], "Beta");

    // A wrong date and a person without the permission are refused.
    assert_eq!(
        w.admin
            .get(&format!("{BASE}/receivables?as_of=not-a-date"))
            .await
            .status,
        400
    );
    assert_eq!(
        w.bob
            .get(&format!("{BASE}/receivables?as_of=2026-03-04"))
            .await
            .status,
        403
    );
    let reader = w.app.with_permissions(&["view_all_reports"]).await;
    let seen = reader
        .get(&format!("{BASE}/receivables?as_of=2026-03-04"))
        .await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["rows"][0]["total_open_amount"], Value::Null);
    assert_eq!(seen.json["rows"][0]["days_1_30_amount"], Value::Null);
    assert_eq!(seen.json["total_open_amount"], Value::Null);
}

#[tokio::test]
async fn profitability_calculates_value_cost_expenses_and_margin_against_the_bill_prices() {
    let w = world().await;
    let reply = w
        .admin
        .get(&format!(
            "{BASE}/profit?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let rows = array_of(&reply.json, "rows");
    let p3 = rows
        .iter()
        .find(|r| r["project_name"] == "Profit Work")
        .expect("Profit Work");
    assert_eq!(p3["work_value"], json!(200));
    assert_eq!(p3["revenue"], json!(150));
    assert_eq!(p3["labor_cost"], json!(120));
    assert_eq!(p3["expenses"], json!(60));
    assert_eq!(p3["project_costs"], json!(25));
    assert_eq!(p3["total_cost"], json!(205));
    assert_eq!(p3["margin"], json!(-5));
    assert_eq!(p3["margin_percent"], json!(-2.5));
    assert_eq!(p3["unknown_cost_hours"], json!(0));
    assert_eq!(p3["mixed_currencies"], json!(false));
    assert_eq!(reply.json["default_currency"], "EUR");
    assert_eq!(reply.json["totals"]["margin"], json!(235));
    assert_eq!(reply.json["totals"]["total_cost"], json!(395));

    // The whole office: Website 380 value, cost 3h*40=120 (admin 3h), Bob's 1.5h*20=30 -> 150;
    // Report 50 value, cost 40. Work value 630 in all.
    let website = rows
        .iter()
        .find(|r| r["project_name"] == "Website")
        .unwrap();
    assert_eq!(website["work_value"], json!(380));
    assert_eq!(website["labor_cost"], json!(150));
    assert_eq!(website["margin"], json!(230));
    assert_eq!(reply.json["totals"]["work_value"], json!(630));

    // An entry without a cost rate is reported as unknown cost hours.
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                     billable, billable_rate, cost_rate, created_at, updated_at)
                 VALUES (?1, ?2, '2026-03-04', '2026-03-04T11:00:00Z', '2026-03-04T12:00:00Z', 3600, 0, NULL, NULL, ?3, ?3)",
                twb_core::rusqlite::params![w.admin_id, w.p3, now],
            )?;
            Ok(())
        })
        .await;
    let unknown = w
        .admin
        .get(&format!(
            "{BASE}/profit?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(unknown.json["unknown_cost_hours"], json!(1));
    assert!(unknown.json["mixed_currency"].is_boolean());

    // A person without view_all_reports is refused; one without see_costs gets nulls.
    assert_eq!(
        w.bob
            .get(&format!(
                "{BASE}/profit?start_date=2026-03-01&end_date=2026-03-04"
            ))
            .await
            .status,
        403
    );
    let reader = w.app.with_permissions(&["view_all_reports"]).await;
    let seen = reader
        .get(&format!(
            "{BASE}/profit?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    let row = array_of(&seen.json, "rows")
        .into_iter()
        .find(|r| r["project_name"] == "Profit Work")
        .unwrap();
    assert_eq!(row["work_value"], Value::Null);
    assert_eq!(row["labor_cost"], Value::Null);
    assert_eq!(row["expenses"], Value::Null);
    assert_eq!(row["margin"], Value::Null);
    assert_eq!(row["margin_percent"], Value::Null);
    assert_eq!(seen.json["totals"]["margin"], Value::Null);
    assert_eq!(
        w.admin
            .get(&format!(
                "{BASE}/profit?start_date=2026-03-04&end_date=2026-03-01"
            ))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn old_report_doors_keep_their_shapes_and_numbers() {
    let w = world().await;
    // /api/v1/reports/summary
    let summary = w
        .admin
        .get("/api/v1/reports/summary?start_date=2026-03-01&end_date=2026-03-04")
        .await;
    assert_eq!(summary.status, 200, "{}", summary.json);
    assert_eq!(summary.json["summary"]["total_hours"], json!(8.5));
    assert_eq!(summary.json["summary"]["billable_hours"], json!(6.5));
    assert_eq!(summary.json["summary"]["total_entries"], json!(6));
    assert_eq!(
        summary.json["summary"]["by_project"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    // Missing hours: 5 weekdays * 8 h = 40 expected.
    let missing = w
        .admin
        .get("/api/v1/reports/missing-hours?start_date=2026-03-02&end_date=2026-03-06&only_missing=false")
        .await;
    assert_eq!(missing.status, 200, "{}", missing.json);
    assert_eq!(missing.json["weekdays"], json!(5));
    let users = array_of(&missing.json, "users");
    assert_eq!(users.len(), 2);
    let admin_row = users
        .iter()
        .find(|u| u["user_id"] == json!(w.admin_id))
        .unwrap();
    assert_eq!(admin_row["expected_hours"], json!(40));
    assert_eq!(admin_row["logged_hours"], json!(7));
    assert_eq!(admin_row["missing_hours"], json!(33));
    let bob_row = users
        .iter()
        .find(|u| u["user_id"] == json!(w.bob_id))
        .unwrap();
    assert_eq!(bob_row["logged_hours"], json!(1.5));
    assert_eq!(bob_row["missing_hours"], json!(38.5));
    assert_eq!(
        w.bob
            .get("/api/v1/reports/missing-hours?start_date=2026-03-02&end_date=2026-03-06")
            .await
            .status,
        403
    );
    assert_eq!(
        w.admin
            .get("/api/v1/reports/missing-hours?start_date=2026-03-02")
            .await
            .status,
        400
    );

    // Estimates vs actuals: task Design 4 h estimated, 3.5 h logged.
    let estimates = w.admin.get("/api/v1/reports/estimates-vs-actuals").await;
    assert_eq!(estimates.status, 200, "{}", estimates.json);
    let task = array_of(&estimates.json, "tasks")
        .into_iter()
        .find(|t| t["task_name"] == "Design")
        .unwrap();
    assert_eq!(task["estimated_hours"], json!(4));
    assert_eq!(task["actual_hours"], json!(3.5));
    assert_eq!(task["variance_hours"], json!(-0.5));
    let project = array_of(&estimates.json, "projects")
        .into_iter()
        .find(|p| p["project_name"] == "Website")
        .unwrap();
    assert_eq!(project["estimated_hours"], json!(4));
    assert_eq!(project["actual_hours"], json!(3.5));
    assert_eq!(
        w.admin
            .get("/reports/api/estimates-vs-actuals?project_id=1")
            .await
            .status,
        200
    );

    // Old analytics doors.
    let day = w.admin.get("/api/analytics/hours-by-day?days=7").await;
    assert_eq!(day.status, 200, "{}", day.json);
    assert_eq!(day.json["labels"].as_array().unwrap().len(), 8);
    assert_eq!(day.json["datasets"][0]["data"][5], json!(2));
    assert_eq!(day.json["datasets"][0]["data"][6], json!(2.5));
    assert_eq!(day.json["datasets"][0]["data"][7], json!(4));
    assert_eq!(
        w.admin
            .get("/api/analytics/hours-by-day?days=x")
            .await
            .status,
        400
    );

    let hour = w.admin.get("/api/analytics/hours-by-hour?days=7").await;
    assert_eq!(hour.status, 200, "{}", hour.json);
    assert_eq!(hour.json["labels"].as_array().unwrap().len(), 24);
    assert_eq!(hour.json["datasets"][0]["data"][9], json!(8.5));

    let billable = w
        .admin
        .get("/api/analytics/billable-vs-nonbillable?days=7")
        .await;
    assert_eq!(billable.json["labels"], json!(["Billable", "Non-Billable"]));
    assert_eq!(billable.json["datasets"][0]["data"], json!([6.5, 2]));

    let projects = w.admin.get("/api/analytics/hours-by-project?days=7").await;
    assert_eq!(projects.json["labels"][0], "Website");
    assert_eq!(projects.json["datasets"][0]["data"][0], json!(4.5));

    let by_user = w.admin.get("/api/analytics/hours-by-user?days=7").await;
    assert_eq!(by_user.status, 200, "{}", by_user.json);
    assert_eq!(by_user.json["datasets"][0]["data"][0], json!(7));
    assert_eq!(
        w.bob
            .get("/api/analytics/hours-by-user?days=7")
            .await
            .status,
        403
    );

    let trends = w.admin.get("/api/analytics/weekly-trends?weeks=4").await;
    assert_eq!(trends.status, 200, "{}", trends.json);
    assert_eq!(trends.json["datasets"][0]["data"], json!([8.5]));

    let efficiency = w
        .admin
        .get("/api/analytics/project-efficiency?days=30")
        .await;
    assert_eq!(efficiency.status, 200, "{}", efficiency.json);
    assert_eq!(efficiency.json["labels"][0], "Website");
    assert_eq!(efficiency.json["datasets"][1]["data"][0], json!(380));
    // Bob sees only his own project and his own revenue.
    let bob_efficiency = w.bob.get("/api/analytics/project-efficiency?days=30").await;
    assert_eq!(bob_efficiency.json["labels"], json!(["Website"]));
    assert_eq!(
        bob_efficiency.json["datasets"][1]["data"],
        json!([Value::Null])
    );

    let today = w
        .admin
        .get("/api/analytics/today-by-task?date=2026-03-03&days=7")
        .await;
    assert_eq!(today.status, 200, "{}", today.json);
    assert!(
        array_of(&today.json, "rows")
            .iter()
            .any(|r| r["label"] == "Website • Design")
    );
    assert!(
        array_of(&today.json, "rows")
            .iter()
            .any(|r| r["label"] == "Website • No task")
    );

    let comparison = w
        .admin
        .get("/api/analytics/summary-with-comparison?days=30")
        .await;
    assert_eq!(comparison.status, 200, "{}", comparison.json);
    assert_eq!(comparison.json["total_hours"], json!(8.5));
    assert_eq!(comparison.json["billable_hours"], json!(6.5));
    assert_eq!(comparison.json["total_entries"], json!(6));
    assert_eq!(comparison.json["active_projects"], json!(3));
    assert_eq!(comparison.json["total_payments"], json!(150));
    assert_eq!(comparison.json["payment_count"], json!(1));

    let tasks = w.admin.get("/api/analytics/task-completion?days=30").await;
    assert_eq!(tasks.status, 200, "{}", tasks.json);
    assert_eq!(tasks.json["completed_count"], json!(1));
    assert_eq!(tasks.json["status_breakdown"]["done"], json!(1));
    assert_eq!(tasks.json["project_completion_rates"][0], json!(100));

    let revenue = w.admin.get("/api/analytics/revenue-metrics?days=30").await;
    assert_eq!(revenue.status, 200, "{}", revenue.json);
    assert_eq!(revenue.json["total_revenue"], json!(630));
    assert_eq!(revenue.json["billable_hours"], json!(6.5));
    assert_eq!(revenue.json["avg_hourly_rate"], json!(96.92));
    let bob_revenue = w.bob.get("/api/analytics/revenue-metrics?days=30").await;
    assert_eq!(bob_revenue.json["total_revenue"], Value::Null);
    assert_eq!(bob_revenue.json["avg_hourly_rate"], Value::Null);
    assert_eq!(bob_revenue.json["billable_hours"], json!(1.5));
    // A person without see_prices gets nulls, not the amounts.
    let reader = w.app.with_permissions(&["view_all_reports"]).await;
    let hidden = reader.get("/api/analytics/revenue-metrics?days=30").await;
    assert_eq!(hidden.status, 200, "{}", hidden.json);
    assert_eq!(hidden.json["total_revenue"], Value::Null);
    assert_eq!(hidden.json["avg_hourly_rate"], Value::Null);
    assert_eq!(hidden.json["project_revenue"], Value::Null);
    let hidden_eff = reader
        .get("/api/analytics/project-efficiency?days=30")
        .await;
    assert_eq!(hidden_eff.json["datasets"][1]["data"][0], Value::Null);

    let insights = w.admin.get("/api/analytics/insights?days=30").await;
    assert_eq!(insights.status, 200, "{}", insights.json);
    assert_eq!(insights.json["insights"][0]["title"], "Low Activity");

    let profitability = w.admin.get("/api/analytics/profitability?days=30").await;
    assert_eq!(profitability.status, 200, "{}", profitability.json);
    let p3 = array_of(&profitability.json, "projects")
        .into_iter()
        .find(|r| r["project_name"] == "Profit Work")
        .unwrap();
    assert_eq!(p3["margin"], json!(-5));
    assert_eq!(
        w.bob
            .get("/api/analytics/profitability?days=30")
            .await
            .status,
        403
    );
    assert_eq!(
        w.admin
            .get("/api/analytics/profitability?days=x")
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn report_pages_overview_week_compare_user_task_project_and_entries() {
    let w = world().await;
    let overview = w.admin.get(&format!("{BASE}/overview")).await;
    assert_eq!(overview.status, 200, "{}", overview.json);
    assert_eq!(overview.json["summary"]["total_hours"], json!(8.5));
    assert_eq!(overview.json["summary"]["billable_hours"], json!(6.5));
    assert_eq!(overview.json["summary"]["active_projects"], json!(3));
    assert_eq!(overview.json["summary"]["total_payments"], json!(150));
    assert_eq!(overview.json["recent_entries"].as_array().unwrap().len(), 6);

    let week = w.admin.get(&format!("{BASE}/week-in-review")).await;
    assert_eq!(week.status, 200, "{}", week.json);
    assert_eq!(week.json["week_start"], "2026-03-02");
    assert_eq!(week.json["total_hours"], json!(8.5));
    assert_eq!(week.json["billable_hours"], json!(6.5));
    assert_eq!(week.json["entry_count"], 6);
    assert_eq!(week.json["top_projects"][0]["name"], "Website");
    assert_eq!(week.json["top_projects"][0]["hours"], json!(4.5));

    let comparison = w
        .admin
        .get(&format!("{BASE}/comparison?period=month"))
        .await;
    assert_eq!(comparison.status, 200, "{}", comparison.json);
    assert_eq!(comparison.json["current"]["hours"], json!(8.5));
    assert_eq!(comparison.json["previous"]["hours"], json!(0));
    assert_eq!(comparison.json["change"], json!(0));

    let summary_page = w.admin.get(&format!("{BASE}/summary-page")).await;
    assert_eq!(summary_page.status, 200, "{}", summary_page.json);
    assert_eq!(summary_page.json["today_hours"], json!(4));
    assert_eq!(summary_page.json["week_hours"], json!(8.5));
    assert_eq!(summary_page.json["month_hours"], json!(8.5));
    assert_eq!(
        summary_page.json["top_projects"].as_array().unwrap().len(),
        3
    );

    let project = w
        .admin
        .get(&format!(
            "{BASE}/project?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(project.status, 200, "{}", project.json);
    let website = array_of(&project.json, "projects_data")
        .into_iter()
        .find(|p| p["name"] == "Website")
        .unwrap();
    assert_eq!(website["total_hours"], json!(4.5));
    assert_eq!(website["billable_hours"], json!(3.5));
    assert_eq!(website["billable_amount"], json!(380));
    assert_eq!(website["total_value"], json!(380));
    let p3 = array_of(&project.json, "projects_data")
        .into_iter()
        .find(|p| p["name"] == "Profit Work")
        .unwrap();
    assert_eq!(p3["total_costs"], json!(25));
    assert_eq!(p3["billable_costs"], json!(0));
    assert_eq!(p3["total_value"], json!(200));
    assert_eq!(project.json["summary"]["total_billable_amount"], json!(630));

    let users = w
        .admin
        .get(&format!(
            "{BASE}/user?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(users.status, 200, "{}", users.json);
    let rows_u = array_of(&users.json, "rows");
    assert_eq!(rows_u.len(), 2);
    let admin_row = rows_u
        .iter()
        .find(|u| u["user_id"] == json!(w.admin_id))
        .unwrap();
    assert_eq!(admin_row["hours"], json!(7));
    assert_eq!(admin_row["billable_hours"], json!(5));
    assert_eq!(admin_row["regular_hours"], json!(7));
    assert_eq!(admin_row["overtime_hours"], json!(0));
    assert_eq!(users.json["summary"]["users_count"], json!(2));
    assert_eq!(users.json["summary"]["projects_count"], json!(3));

    let tasks = w
        .admin
        .get(&format!(
            "{BASE}/task?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(tasks.status, 200, "{}", tasks.json);
    assert_eq!(tasks.json["rows"][0]["task_name"], "Design");
    assert_eq!(tasks.json["rows"][0]["hours"], json!(3.5));
    assert_eq!(tasks.json["rows"][0]["entries_count"], json!(2));
    assert_eq!(tasks.json["summary"]["total_hours"], json!(3.5));

    let entries = w
        .admin
        .get(&format!(
            "{BASE}/time-entries?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(entries.status, 200, "{}", entries.json);
    assert_eq!(entries.json["total"], 6);
    assert_eq!(entries.json["total_hours"], json!(8.5));
    assert_eq!(entries.json["items"].as_array().unwrap().len(), 6);
    let billed = w
        .admin
        .get(&format!(
            "{BASE}/time-entries?start_date=2026-03-01&end_date=2026-03-04&billed=yes"
        ))
        .await;
    assert_eq!(billed.json["total"], 0);
    let bob_only = w
        .admin
        .get(&format!(
            "{BASE}/time-entries?start_date=2026-03-01&end_date=2026-03-04&user_id={}",
            w.bob_id
        ))
        .await;
    assert_eq!(bob_only.json["total"], 1);
    assert_eq!(bob_only.json["items"][0]["hours"], json!(1.5));
    assert_eq!(
        w.admin
            .get(&format!(
                "{BASE}/time-entries?start_date=2026-03-01&end_date=2026-03-04&billed=maybe"
            ))
            .await
            .status,
        400
    );
    assert_eq!(
        w.bob
            .get(&format!("{BASE}/time-entries?user_id={}", w.admin_id))
            .await
            .status,
        403
    );

    let unpaid = w
        .admin
        .get(&format!(
            "{BASE}/unpaid-hours?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(unpaid.status, 200, "{}", unpaid.json);
    assert_eq!(unpaid.json["summary"]["total_unpaid_hours"], json!(6.5));
    assert_eq!(unpaid.json["summary"]["total_estimated_amount"], json!(630));
    assert_eq!(unpaid.json["summary"]["clients_count"], json!(3));
    assert_eq!(unpaid.json["client_data"][0]["client_name"], "Acme");
    assert_eq!(unpaid.json["client_data"][0]["total_hours"], json!(3.5));
    assert_eq!(
        unpaid.json["client_data"][0]["estimated_amount"],
        json!(380)
    );
    assert_eq!(
        unpaid.json["client_data"][0]["projects"][0]["show_rate"],
        json!(false)
    );
}

#[tokio::test]
async fn stats_productivity_and_week_comparison_follow_the_old_shapes() {
    let w = world().await;
    let stats = w.admin.get("/api/stats").await;
    assert_eq!(stats.status, 200, "{}", stats.json);
    assert_eq!(stats.json["today_hours"], json!(4));
    assert_eq!(stats.json["week_hours"], json!(8.5));
    assert_eq!(stats.json["month_hours"], json!(8.5));
    assert_eq!(stats.json["total_hours"], json!(7));
    assert_eq!(stats.json["standard_hours_per_day"], json!(8));
    assert_eq!(stats.json["today_overtime_hours"], json!(0));

    let productivity = w.admin.get("/api/productivity/stats?period=30").await;
    assert_eq!(productivity.status, 200, "{}", productivity.json);
    assert_eq!(productivity.json["ok"], json!(true));
    assert_eq!(productivity.json["period"], json!(30));
    assert_eq!(productivity.json["summary"]["today_hours"], json!(4));
    assert_eq!(productivity.json["summary"]["week_hours"], json!(7));
    assert_eq!(productivity.json["summary"]["week_goal_hours"], json!(40));
    assert_eq!(productivity.json["summary"]["week_goal_percent"], json!(18));
    assert_eq!(
        productivity.json["summary"]["billable_percent_week"],
        json!(71)
    );
    assert_eq!(productivity.json["streak"]["current_streak"], json!(3));
    assert_eq!(productivity.json["streak"]["longest_streak"], json!(3));
    assert_eq!(
        productivity.json["daily_breakdown"]
            .as_array()
            .unwrap()
            .len(),
        14
    );
    assert_eq!(productivity.json["heatmap"].as_array().unwrap().len(), 84);
    assert!(
        array_of(&productivity.json, "projects")
            .iter()
            .any(|p| p["name"] == "Website")
    );
    assert!(!productivity.json["insights"].as_array().unwrap().is_empty());
    assert_eq!(
        w.app
            .anonymous()
            .get("/api/productivity/stats")
            .await
            .status,
        401
    );

    let week = w.admin.get("/api/reports/week-comparison").await;
    assert_eq!(week.status, 200, "{}", week.json);
    assert_eq!(week.json["current_week"]["total_hours"], json!(7));
    assert_eq!(week.json["last_week"]["total_hours"], json!(0));
    assert_eq!(week.json["change_percent"], Value::Null);
    assert_eq!(
        week.json["current_week"]["by_day"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[tokio::test]
async fn saved_views_and_share_links_work_and_stay_with_their_owner() {
    let w = world().await;
    let saved = w
        .admin
        .post(
            &format!("{BASE}/views"),
            json!({
                "name": "March by person",
                "report": "time",
                "scope": "private",
                "filters": {"group_by": "person", "start_date": "2026-03-01", "end_date": "2026-03-04"}
            }),
        )
        .await;
    assert_eq!(saved.status, 201, "{}", saved.json);
    let id = saved.json["view"]["id"].as_i64().unwrap();
    assert_eq!(saved.json["view"]["report"], "time");
    assert_eq!(saved.json["view"]["filters"]["group_by"], "person");

    let list = w.admin.get(&format!("{BASE}/views?report=time")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["views"].as_array().unwrap().len(), 1);
    // Bob cannot see the private view; a wrong save is refused.
    assert_eq!(
        w.bob.get(&format!("{BASE}/views")).await.json["views"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        w.admin
            .post(
                &format!("{BASE}/views"),
                json!({"name": " ", "report": "time"})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        w.admin
            .post(
                &format!("{BASE}/views"),
                json!({"name": "x", "report": "time", "scope": "world"})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        w.bob.delete(&format!("{BASE}/views/{id}")).await.status,
        404
    );

    // Share link with a password and an expiry.
    let share = w
        .admin
        .post(
            &format!("{BASE}/saved/{id}/share"),
            json!({"expiry": "7d", "password": "open-sesame"}),
        )
        .await;
    assert_eq!(share.status, 201, "{}", share.json);
    let token = share.json["link"]["token"].as_str().unwrap().to_owned();
    assert_eq!(share.json["link"]["requires_password"], json!(true));
    assert_eq!(share.json["link"]["is_active"], json!(true));
    assert!(share.json["url"].as_str().unwrap().contains(&token));
    assert!(share.json["link"]["expires_at"].is_string());

    // The link is stored with the report configuration snapshot.
    let stored_token = token.clone();
    let stored: (String, String, i64) = w
        .app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT report_name, report_config_snapshot, is_active FROM shared_report_links WHERE token = ?1",
                [&stored_token],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(stored.0, "March by person");
    assert!(stored.1.contains("\"report\":\"time\""));
    assert_eq!(stored.2, 1);

    // Shared link rules: the password opens it, a wrong one does not.
    let link_token = token.clone();
    let link = w
        .app
        .read(move |r| twb_reports::pages::resolve_token(r, &link_token))
        .await
        .unwrap();
    assert!(link.check_password(Some("open-sesame")));
    assert!(!link.check_password(Some("wrong")));
    assert!(!link.check_password(None));
    assert!(link.is_accessible(twb_core::Instant::parse("2026-03-04T10:00:00Z").unwrap()));
    assert!(link.is_expired(twb_core::Instant::parse("2026-04-01T10:00:00Z").unwrap()));

    // Bad expiry and other people's views are refused.
    assert_eq!(
        w.admin
            .post(&format!("{BASE}/saved/{id}/share"), json!({"expiry": "1y"}))
            .await
            .status,
        400
    );
    assert_eq!(
        w.bob
            .post(&format!("{BASE}/saved/{id}/share"), json!({"expiry": "7d"}))
            .await
            .status,
        404
    );

    // Revoke the link.
    let revoke = w
        .admin
        .delete(&format!("{BASE}/saved/{id}/share/{token}"))
        .await;
    assert_eq!(revoke.status, 200, "{}", revoke.json);
    assert_eq!(revoke.json["message"], "Share link revoked successfully");
    let active_token = token.clone();
    let active = w
        .app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT is_active FROM shared_report_links WHERE token = ?1",
                [&active_token],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(active, 0);
    assert_eq!(
        w.admin
            .delete(&format!("{BASE}/saved/{id}/share/not-a-token"))
            .await
            .status,
        404
    );

    // Update by id, then delete.
    let updated = w
        .admin
        .post(
            &format!("{BASE}/views"),
            json!({"id": id, "name": "March by project", "report": "time", "filters": {"group_by": "project"}}),
        )
        .await;
    assert_eq!(updated.status, 201, "{}", updated.json);
    assert_eq!(updated.json["view"]["name"], "March by project");
    let deleted = w.admin.delete(&format!("{BASE}/views/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(
        w.admin.get(&format!("{BASE}/views")).await.json["views"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn exports_are_csv_excel_and_pdf_and_never_show_hidden_money() {
    let w = world().await;
    let query = "?start_date=2026-03-01&end_date=2026-03-04";
    let csv = w
        .admin
        .get(&format!("{BASE}/time.csv{query}&group_by=project"))
        .await;
    assert_eq!(csv.status, 200);
    assert!(
        csv.text()
            .starts_with("\u{feff}Project,Currency,Total Hours")
    );
    assert!(csv.text().contains("Website,EUR,4.5,3.5,1,380"));
    let xlsx = w
        .admin
        .get(&format!("{BASE}/time.xlsx{query}&group_by=project"))
        .await;
    assert_eq!(xlsx.status, 200);
    assert!(xlsx.body.starts_with(b"PK"));
    let pdf = w
        .admin
        .get(&format!("{BASE}/time.pdf{query}&group_by=project"))
        .await;
    assert_eq!(pdf.status, 200);
    assert!(pdf.body.starts_with(b"%PDF"));

    for name in [
        "project",
        "user",
        "task",
        "time-entries",
        "unpaid-hours",
        "estimates-vs-actuals",
        "summary",
    ] {
        for ext in ["csv", "xlsx", "pdf"] {
            let reply = w.admin.get(&format!("{BASE}/{name}.{ext}{query}")).await;
            assert_eq!(
                reply.status,
                200,
                "{name}.{ext}: {}",
                String::from_utf8_lossy(&reply.body[..reply.body.len().min(200)])
            );
        }
    }
    let profit_xlsx = w.admin.get(&format!("{BASE}/profit.xlsx{query}")).await;
    assert!(profit_xlsx.body.starts_with(b"PK"));
    let profit_pdf = w.admin.get(&format!("{BASE}/profit.pdf{query}")).await;
    assert!(profit_pdf.body.starts_with(b"%PDF"));
    let receivables_csv = w
        .admin
        .get(&format!("{BASE}/receivables.csv?as_of=2026-03-04"))
        .await;
    assert!(receivables_csv.text().contains("Not due"));
    assert!(receivables_csv.text().contains("260.5"));
    let uninvoiced_csv = w.admin.get(&format!("{BASE}/uninvoiced.csv{query}")).await;
    assert!(uninvoiced_csv.text().contains("Acme,Website,2,3.5"));
    let user_entries = w
        .admin
        .get(&format!("{BASE}/user/entries.xlsx{query}"))
        .await;
    assert!(user_entries.body.starts_with(b"PK"));

    // A person without see_prices / see_costs gets no money columns in any file.
    let reader = w.app.with_permissions(&["view_all_reports"]).await;
    let time_csv = reader
        .get(&format!("{BASE}/time.csv{query}&group_by=project"))
        .await;
    assert_eq!(time_csv.status, 200);
    assert!(
        time_csv.text().starts_with(
            "\u{feff}Project,Currency,Total Hours,Billable Hours,Non-billable Hours\r\n"
        ),
        "{}",
        time_csv.text()
    );
    assert!(!time_csv.text().contains("380"));
    let receivables = reader
        .get(&format!("{BASE}/receivables.csv?as_of=2026-03-04"))
        .await;
    assert!(!receivables.text().contains("Not due"));
    assert!(!receivables.text().contains("200"));
    let profit_csv = reader.get(&format!("{BASE}/profit.csv{query}")).await;
    assert_eq!(profit_csv.status, 200);
    assert!(!profit_csv.text().contains("Cost of People"));
    assert!(!profit_csv.text().contains("Profit %"));
    assert!(!profit_csv.text().contains("Total Cost"));
    let profit_pdf = reader.get(&format!("{BASE}/profit.pdf{query}")).await;
    assert_eq!(profit_pdf.status, 200);
    assert!(profit_pdf.body.starts_with(b"%PDF"));
}

#[tokio::test]
async fn api_keys_need_the_report_scopes() {
    let w = world().await;
    let reader_key = w.app.api_key(&w.admin, &["read:reports"]).await;
    let reply = reader_key
        .get(&format!(
            "{BASE}/time?start_date=2026-03-01&end_date=2026-03-04&group_by=project"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let wrong_key = w.app.api_key(&w.admin, &["read:projects"]).await;
    assert_eq!(
        wrong_key
            .get(&format!(
                "{BASE}/time?start_date=2026-03-01&end_date=2026-03-04"
            ))
            .await
            .status,
        403
    );
    // A share link needs write:reports.
    let view = w
        .admin
        .post(
            &format!("{BASE}/views"),
            json!({"name": "Key view", "report": "time"}),
        )
        .await;
    let id = view.json["view"]["id"].as_i64().unwrap();
    assert_eq!(
        reader_key
            .post(
                &format!("{BASE}/saved/{id}/share"),
                json!({"expiry": "never"})
            )
            .await
            .status,
        403
    );
    let writer_key = w.app.api_key(&w.admin, &["write:reports"]).await;
    let shared = writer_key
        .post(
            &format!("{BASE}/saved/{id}/share"),
            json!({"expiry": "never"}),
        )
        .await;
    assert_eq!(shared.status, 201, "{}", shared.json);
    assert_eq!(shared.json["link"]["expires_at"], Value::Null);
}

#[tokio::test]
async fn a_csp_report_is_taken_without_sign_in() {
    let w = world().await;
    let reply = w
        .app
        .anonymous()
        .post(
            "/csp-report",
            json!({"csp-report": {"violated-directive": "script-src", "blocked-uri": "inline", "document-uri": "/reports"}}),
        )
        .await;
    assert_eq!(reply.status, 204, "{}", reply.json);
}

#[tokio::test]
async fn a_csp_report_has_a_limit_of_60_a_minute_from_one_address() {
    let w = world().await;
    let body = json!({"csp-report": {"violated-directive": "script-src", "blocked-uri": "inline", "document-uri": "/reports"}});
    for i in 0..60 {
        let reply = w.app.anonymous().post("/csp-report", body.clone()).await;
        assert_eq!(reply.status, 204, "report {i}: {}", reply.json);
    }
    let limited = w.app.anonymous().post("/csp-report", body).await;
    assert_eq!(limited.status, 429, "{}", limited.json);
    assert_eq!(limited.json["code"], "rate_limited", "{}", limited.json);
}

// ------------------------------------------------------------------- repair tests (review 8)

#[tokio::test]
async fn a_report_rate_is_hidden_without_see_prices() {
    let w = world().await;
    let unpaid = w
        .bob
        .get(&format!(
            "{BASE}/unpaid-hours?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    let project = &unpaid.json["client_data"][0]["projects"][0];
    assert_eq!(project["estimated_amount"], Value::Null);
    assert!(
        project.get("rate").is_none(),
        "rate must not be a reply key: {project}"
    );
    assert_eq!(project["hourly_rate"], Value::Null);
    assert_eq!(project["show_rate"], Value::Null);
    let admin_unpaid = w
        .admin
        .get(&format!(
            "{BASE}/unpaid-hours?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(
        admin_unpaid.json["client_data"][0]["projects"][0]["hourly_rate"],
        json!(100)
    );

    let reader = w.app.with_permissions(&["view_all_reports"]).await;
    let uninvoiced = reader
        .get(&format!(
            "{BASE}/uninvoiced?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    let entry = &uninvoiced.json["entries"][0];
    assert_eq!(entry["amount"], Value::Null);
    assert!(
        entry.get("rate").is_none(),
        "rate must not be a reply key: {entry}"
    );
    assert_eq!(entry["hourly_rate"], Value::Null);
}

#[tokio::test]
async fn a_restricted_subcontractor_sees_only_visible_projects_in_reports() {
    let w = world().await;
    let sub = w.app.role("subcontractor").await;
    let sub_id = sub.user_id;
    let p3 = w.p3;
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO user_clients (user_id, client_id, created_at) VALUES (?1, 1, ?2)",
                twb_core::rusqlite::params![sub_id, now],
            )?;
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                     duration_seconds, billable, billable_rate, cost_rate, created_at, updated_at)
                 VALUES (?1, ?2, NULL, '2026-03-02', '2026-03-02T09:00:00Z', '2026-03-02T10:00:00Z',
                     3600, 1, ?3, 0, ?4, ?4)",
                twb_core::rusqlite::params![sub_id, p3, twb_core::Dec4::parse("100")?, now],
            )?;
            Ok(())
        })
        .await;
    let unpaid = sub
        .get(&format!(
            "{BASE}/unpaid-hours?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(unpaid.status, 200, "{}", unpaid.json);
    assert!(
        unpaid.json["client_data"].as_array().unwrap().is_empty(),
        "a restricted subcontractor must not see a foreign client's hours: {}",
        unpaid.json
    );
    let summary = sub
        .get(&format!(
            "{BASE}/summary?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    assert_eq!(summary.status, 200, "{}", summary.json);
    assert_eq!(summary.json["summary"]["total_hours"], json!(0));
    assert_eq!(
        summary.json["summary"]["by_project"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let overview = sub.get(&format!("{BASE}/overview")).await;
    assert_eq!(overview.json["summary"]["total_hours"], json!(0));
    let analytics = sub.get("/api/v1/analytics/hours-by-day?days=30").await;
    assert_eq!(analytics.status, 200, "{}", analytics.json);
    assert!(
        analytics.json["datasets"][0]["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v == &json!(0)),
        "analytics must not show foreign hours: {}",
        analytics.json
    );
}

#[tokio::test]
async fn report_options_hide_foreign_tasks_and_users() {
    let w = world().await;
    let options = w.bob.get(&format!("{BASE}/options")).await;
    assert_eq!(options.status, 200, "{}", options.json);
    assert_eq!(options.json["projects"].as_array().unwrap().len(), 0);
    assert_eq!(options.json["tasks"].as_array().unwrap().len(), 0);
    assert_eq!(options.json["users"].as_array().unwrap().len(), 0);
    let admin = w.admin.get(&format!("{BASE}/options")).await;
    assert!(!admin.json["tasks"].as_array().unwrap().is_empty());
    assert!(!admin.json["users"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn project_report_fee_only_follows_the_project_filter() {
    let w = world().await;
    let admin_id = w.admin_id;
    let pa = w
        .app
        .write(move |tx| {
            let now = tx.now();
            let mut first = 0;
            for name in ["Fee A", "Fee B"] {
                tx.execute(
                    "INSERT INTO projects (name, client_id, is_fixed_fee, billable, status, created_by, created_at, updated_at)
                     VALUES (?1, 1, 1, 1, 'active', ?2, ?3, ?3)",
                    twb_core::rusqlite::params![name, admin_id, now],
                )?;
                let pid = tx.last_insert_rowid();
                if first == 0 {
                    first = pid;
                }
                tx.execute(
                    "INSERT INTO project_fees (project_id, name, fee_date, amount, created_by, created_at)
                     VALUES (?1, 'Fee', '2026-03-02', ?2, ?3, ?4)",
                    twb_core::rusqlite::params![pid, twb_core::Dec4::parse("500")?, admin_id, now],
                )?;
            }
            Ok(first)
        })
        .await;
    let reply = w
        .admin
        .get(&format!(
            "{BASE}/project?start_date=2026-03-01&end_date=2026-03-04&project_id={pa}"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let names: Vec<String> = reply.json["projects_data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["name"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(names, vec!["Fee A"]);
    assert_eq!(reply.json["summary"]["fees"], json!(500));
}

#[tokio::test]
async fn uninvoiced_rounds_once_per_project_line() {
    let w = world().await;
    let admin_id = w.admin_id;
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('Round Client', 'active', ?1, ?1)",
                [now],
            )?;
            let c = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, hourly_rate, billable, status, created_at, updated_at)
                 VALUES ('Round Project', ?1, ?2, 1, 'active', ?3, ?3)",
                twb_core::rusqlite::params![c, twb_core::Dec4::parse("33.33")?, now],
            )?;
            let p = tx.last_insert_rowid();
            for _ in 0..3 {
                tx.execute(
                    "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                         billable, billable_rate, cost_rate, created_at, updated_at)
                     VALUES (?1, ?2, '2026-03-02', '2026-03-02T09:00:00Z', '2026-03-02T09:00:36Z', 36, 1, ?3, 0, ?4, ?4)",
                    twb_core::rusqlite::params![admin_id, p, twb_core::Dec4::parse("33.33")?, now],
                )?;
            }
            Ok(())
        })
        .await;
    let reply = w
        .admin
        .get(&format!(
            "{BASE}/uninvoiced?start_date=2026-03-01&end_date=2026-03-04"
        ))
        .await;
    let row = reply.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["project_name"] == "Round Project")
        .cloned()
        .unwrap();
    assert_eq!(row["hours"], json!(0.03));
    assert_eq!(row["amount"], json!(1));
}

#[tokio::test]
async fn credited_amount_is_hidden_without_see_prices() {
    let w = world().await;
    let admin_id = w.admin_id;
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO credit_notes (invoice_id, credit_number, amount, status, issue_date, total_amount,
                     created_by, created_at, updated_at)
                 VALUES (1, 'CN-1', ?1, 'issued', '2026-03-01', ?1, ?2, ?3, ?3)",
                twb_core::rusqlite::params![twb_core::Dec4::parse("50")?, admin_id, now],
            )?;
            Ok(())
        })
        .await;
    let reader = w.app.with_permissions(&["view_all_reports"]).await;
    let reply = reader
        .get(&format!("{BASE}/receivables?as_of=2026-03-04"))
        .await;
    let inv = reply.json["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["invoice_number"] == "INV-1")
        .cloned()
        .unwrap();
    assert_eq!(inv["total_amount"], Value::Null);
    assert_eq!(inv["open_amount"], Value::Null);
    assert_eq!(inv["credited_amount"], Value::Null);
    let admin = w
        .admin
        .get(&format!("{BASE}/receivables?as_of=2026-03-04"))
        .await;
    let inv = admin.json["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["invoice_number"] == "INV-1")
        .cloned()
        .unwrap();
    assert_eq!(inv["credited_amount"], json!(50));
}

#[tokio::test]
async fn analytics_days_and_weeks_are_limited() {
    let w = world().await;
    let day = w
        .admin
        .get("/api/v1/analytics/hours-by-day?days=5000000")
        .await;
    assert_eq!(day.status, 200, "{}", day.json);
    assert!(day.json["labels"].as_array().unwrap().len() <= 366);
    let weeks = w
        .admin
        .get("/api/v1/analytics/weekly-trends?weeks=5000000")
        .await;
    assert_eq!(weeks.status, 200, "{}", weeks.json);
    assert!(weeks.json["labels"].as_array().unwrap().len() <= 53);
}
