use std::path::PathBuf;

use serde_json::{Value, json};
use twb_core::Dec4;
use twb_core::testing::TestApp;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/harvest_move")
}

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_expenses::area(),
        twb_prices::area(),
        twb_harvest::area(),
    ])
    .await
}

fn d(text: &str) -> Dec4 {
    Dec4::parse(text).unwrap()
}

fn copy_fixture() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "twb-harvest-fixture-{}-{}",
        std::process::id(),
        twb_core::auth::random_token()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect::<String>()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(fixture()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            std::fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
        }
    }
    dir
}

fn read_json(path: &std::path::Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn write_json(path: &std::path::Path, value: &Value) {
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

#[tokio::test]
async fn load_imports_the_harvest_export_and_reports_it() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET email = 'admin@example.com' WHERE id = ?1",
            [admin_id],
        )?;
        Ok(())
    })
    .await;
    let folder = fixture();
    let (report, tasks) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(report.ok, "warnings: {:#?}", report.warnings);
    assert!(report.saved);
    assert_eq!(report.created.users, 2);
    assert_eq!(report.created.clients, 2);
    assert_eq!(report.created.contacts, 2);
    assert_eq!(report.created.projects, 4);
    assert_eq!(report.created.tasks, 4);
    assert_eq!(report.created.rates, 3);
    assert_eq!(report.created.time_entries, 9);
    assert_eq!(report.created.expense_categories, 1);
    assert_eq!(report.created.expenses, 1);
    assert_eq!(report.created.invoices, 3);
    assert_eq!(report.created.payments, 1);
    assert_eq!(report.created.fees, 1);
    assert_eq!(report.already_there.users, 1);
    assert_eq!(report.skipped.time_entries, 1);
    assert_eq!(
        report.created_users_notice.as_deref(),
        Some(
            "2 people were created; each must use \"forgot password\" or get a password from an admin. Email notices are off for new people until they turn them on."
        )
    );
    assert!(tasks.is_empty());
    assert_eq!(report.running_timers.len(), 1);
    assert_eq!(report.running_timers[0].id, json!(10));
    assert_eq!(
        report.hours_by_year.file.get(&2024).copied(),
        Some(d("1.58"))
    );
    assert_eq!(
        report.hours_by_year.database.get(&2025).copied(),
        Some(d("32"))
    );
    assert!(report.hours_by_year.ok);
    assert!(report.billable_amount_by_year.ok);
    assert_eq!(report.uninvoiced_billable_hours.file, d("28"));
    assert!(report.uninvoiced_billable_hours.ok);
    assert_eq!(report.rate_differences.count, 0);
    assert_eq!(report.not_loaded.get("roles").copied(), Some(2));
    assert_eq!(report.not_loaded.get("pto_balances").copied(), Some(2));

    let (users, clients, projects, tasks_count, entries, rates, invoices, payments, fees, expenses): (
        i64, i64, i64, i64, i64, i64, i64, i64, i64, i64,
    ) = app
        .read(|r| {
            Ok((
                r.query_row("SELECT count(*) FROM users", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM clients", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM projects", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM tasks", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM rate_overrides", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM invoices", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM payments", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM project_fees", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM expenses", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!(
        (
            users,
            clients,
            projects,
            tasks_count,
            entries,
            rates,
            invoices,
            payments,
            fees,
            expenses
        ),
        (3, 2, 4, 4, 9, 3, 3, 1, 1, 1)
    );

    // A second run adds nothing.
    let folder = fixture();
    let (second, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(
        second.ok,
        "warnings: {:#?}\ndifferent: {:#?}\nclosed: {:?}\ninvoices: {:?}\nexpenses: {:?}",
        second.warnings, second.different, second.closed, second.invoices, second.expenses
    );
    assert!(second.saved);
    assert_eq!(
        (
            second.created.users,
            second.created.clients,
            second.created.projects,
            second.created.time_entries,
            second.created.invoices,
            second.created.payments,
            second.created.fees,
        ),
        (0, 0, 0, 0, 0, 0, 0)
    );
    assert!(second.warnings.is_empty(), "{:?}", second.warnings);
}

#[tokio::test]
async fn a_dry_run_reports_and_saves_nothing() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let folder = fixture();
    let (report, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, true, &[]))
        .await;
    assert!(report.ok);
    assert!(report.dry_run);
    assert!(!report.saved);
    assert_eq!(report.created.time_entries, 9);
    let counts: (i64, i64, i64, i64, i64) = app
        .read(|r| {
            Ok((
                r.query_row("SELECT count(*) FROM harvest_import_map", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM clients", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM projects", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM invoices", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!(counts, (0, 0, 0, 0, 0));
}

#[tokio::test]
async fn a_bad_time_entry_rolls_back_everything() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let folder = copy_fixture();
    let entries_path = folder.join("time_entries.json");
    let mut entries = read_json(&entries_path);
    entries.as_array_mut().unwrap().push(json!({
        "id": 11,
        "spent_date": "2025-09-01",
        "user": {"id": 102},
        "client": {"id": 201},
        "project": {"id": 401},
        "task": {"id": 704, "name": "Internal Admin"},
        "hours": 1.0,
        "billable": true,
        "billable_rate": 110.0,
        "cost_rate": 40.0,
        "is_billed": false,
        "is_running": false,
        "started_time": "quarter past noon"
    }));
    write_json(&entries_path, &entries);
    let folder_for_load = folder.clone();
    let result = app
        .app
        .write(move |tx| twb_harvest::load::execute(tx, &folder_for_load, admin_id, false, &[]))
        .await;
    assert!(result.is_err());
    let counts: (i64, i64, i64) = app
        .read(|r| {
            Ok((
                r.query_row("SELECT count(*) FROM clients", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM harvest_import_map", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!(counts, (0, 0, 0));
    let _ = std::fs::remove_dir_all(&folder);
}

#[allow(clippy::type_complexity)]
#[tokio::test]
async fn rate_windows_cost_rates_tasks_and_invoice_money_match_harvest() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let folder = fixture();
    let (report, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(report.ok);
    let (windows, costs, tasks, entries, invoice_rows, fee, policy): (
        Vec<(String, Option<String>, Option<String>, Dec4)>,
        Vec<(Dec4, String, String)>,
        Vec<(String, String, Option<Dec4>)>,
        Vec<(String, i64, Option<Dec4>, Option<Dec4>, bool, String)>,
        Vec<(String, String, String, Dec4, Dec4, Dec4)>,
        (String, String, Dec4),
        i64,
    ) = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT p.name, ro.effective_from, ro.effective_to, ro.hourly_rate
                 FROM rate_overrides ro JOIN projects p ON p.id = ro.project_id
                 JOIN users u ON u.id = ro.user_id ORDER BY ro.id",
            )?;
            let windows = q
                .query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            let mut q = r.prepare(
                "SELECT u.cost_rate, coalesce(u.start_date, ''), usr.email
                 FROM user_cost_rates u JOIN users usr ON usr.id = u.user_id ORDER BY u.id",
            )?;
            let costs = q
                .query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            let mut q = r.prepare(
                "SELECT p.name, t.status, t.hourly_rate
                 FROM tasks t JOIN projects p ON p.id = t.project_id ORDER BY t.id",
            )?;
            let tasks = q
                .query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            let mut q = r.prepare(
                "SELECT t.notes, t.duration_seconds, t.billable_rate,
                        t.cost_rate, t.paid, coalesce(t.invoice_number, '')
                 FROM time_entries t ORDER BY t.id",
            )?;
            let entries = q
                .query_map([], |x| {
                    Ok((
                        x.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        x.get(1)?,
                        x.get(2)?,
                        x.get(3)?,
                        x.get(4)?,
                        x.get(5)?,
                    ))
                })?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            let mut q = r.prepare(
                "SELECT invoice_number, status, currency_code, tax_amount,
                        tax2_amount, amount_paid
                 FROM invoices ORDER BY id",
            )?;
            let invoices = q
                .query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?)))?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            let fee = r.query_row(
                "SELECT name, fee_date, amount FROM project_fees",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?;
            let policy: i64 = r.query_row(
                "SELECT count(*) FROM reminder_policies WHERE name = 'Harvest bills: no reminders' AND active = 1 AND is_default = 0",
                [],
                |x| x.get(0),
            )?;
            Ok((windows, costs, tasks, entries, invoices, fee, policy))
        })
        .await;

    assert_eq!(windows.len(), 3);
    assert_eq!(windows[0].0, "People Billing");
    assert_eq!(windows[0].1.as_deref(), Some("2024-01-01"));
    assert_eq!(windows[0].2.as_deref(), Some("2025-06-30"));
    assert_eq!(windows[0].3, d("100"));
    assert_eq!(windows[1].1.as_deref(), Some("2025-07-01"));
    assert_eq!(windows[1].2, None);
    assert_eq!(windows[1].3, d("125"));
    assert_eq!(windows[2].3, d("140"));
    assert_eq!(costs.len(), 3);
    assert_eq!(costs[0].0, d("40"));
    assert_eq!(costs[0].1, "2024-01-01");
    assert_eq!(tasks.len(), 4);
    let design = tasks.iter().find(|t| t.0 == "Task Billing").unwrap();
    assert_eq!(design.1, "todo");
    assert_eq!(design.2, Some(d("150")));
    assert_eq!(entries.len(), 9);
    let first = entries
        .iter()
        .find(|e| e.0 == "Discovery on project billing")
        .unwrap();
    assert_eq!(first.1, 4788);
    assert!(first.2.is_some());
    assert!(first.4);
    assert_eq!(first.5, "INV-100");
    assert_eq!(
        entries
            .iter()
            .find(|e| e.0 == "Zero-hour planning note")
            .unwrap()
            .1,
        0
    );
    let long = entries
        .iter()
        .find(|e| e.0 == "Long entry crossing midnight")
        .unwrap();
    assert_eq!(long.1, 90000);
    assert_eq!(invoice_rows.len(), 3);
    assert_eq!(
        invoice_rows[0],
        (
            "INV-100".into(),
            "paid".into(),
            "USD".into(),
            d("0"),
            d("0"),
            d("146.3")
        )
    );
    assert_eq!(invoice_rows[1].1, "paid");
    assert_eq!(invoice_rows[1].5, d("560"));
    assert_eq!(invoice_rows[2].1, "overdue");
    // Bills store both taxes together in tax_amount (first + second).
    assert_eq!(invoice_rows[2].3, d("15.5"));
    assert_eq!(invoice_rows[2].4, d("10.5"));
    assert_eq!(fee, ("Milestone 1".into(), "2024-06-01".into(), d("1250")));
    assert_eq!(policy, 1);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("902") && w.contains("no payment rows"))
    );
}

#[tokio::test]
async fn a_rate_above_four_decimals_is_kept_in_the_map_and_warns() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let folder = copy_fixture();
    let entries_path = folder.join("time_entries.json");
    let mut entries = read_json(&entries_path);
    for row in entries.as_array_mut().unwrap() {
        if row["id"] == 8 {
            row["billable_rate"] = json!(150.12345);
        }
    }
    write_json(&entries_path, &entries);
    let folder_for_load = folder.clone();
    let (report, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder_for_load, admin_id, false, &[]))
        .await;
    assert!(report.ok, "{:?}", report.warnings);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("more than 4 decimals"))
    );
    // The loaded price is the Harvest price to four decimals, on a bill too.
    assert_eq!(report.rate_differences.count, 0);
    let (stored, map_data): (Dec4, String) = app
        .read(|r| {
            let stored: Dec4 = r.query_row(
                "SELECT billable_rate FROM time_entries WHERE notes = 'Design task work'",
                [],
                |x| x.get(0),
            )?;
            let map_data: String = r.query_row(
                "SELECT data FROM harvest_import_map WHERE kind = 'time_entry' AND harvest_id = '8'",
                [],
                |x| x.get(0),
            )?;
            Ok((stored, map_data))
        })
        .await;
    assert_eq!(stored, d("150.1235"));
    let map_data: Value = serde_json::from_str(&map_data).unwrap();
    assert_eq!(map_data["billable_rate"], "150.12345");
    assert!(report.unbilled_at_wrong_rate.is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn rates_use_amount_and_dates_with_a_default_fallback() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let folder = copy_fixture();
    let rates_path = folder.join("billable_rates.json");
    let mut rates = read_json(&rates_path);
    for row in rates.as_array_mut().unwrap() {
        if row["id"] == 1001 {
            row["amount"] = json!(99.25);
            row.as_object_mut().unwrap().remove("start_date");
        }
        if row["id"] == 1003 {
            row["start_date"] = Value::Null;
            row["end_date"] = Value::Null;
        }
    }
    rates.as_array_mut().unwrap().retain(|r| r["id"] != 1004);
    write_json(&rates_path, &rates);
    let assignments_path = folder.join("user_assignments.json");
    let mut assignments = read_json(&assignments_path);
    for row in assignments.as_array_mut().unwrap() {
        if row["id"] == 502 {
            row["use_default_rates"] = json!(true);
            row["hourly_rate"] = Value::Null;
        }
    }
    assignments.as_array_mut().unwrap().push(json!({
        "id": 503,
        "project": {"id": 402, "name": "People Billing"},
        "user": {"id": 103, "name": "Bob Inactive"},
        "is_active": true,
        "is_project_manager": false,
        "use_default_rates": true,
        "hourly_rate": null,
        "budget": 250.0
    }));
    let count = assignments.as_array().unwrap().len();
    write_json(&assignments_path, &assignments);
    let manifest_path = folder.join("manifest.json");
    let mut manifest = read_json(&manifest_path);
    manifest["resources"]["billable_rates"]["count"] = json!(rates.as_array().unwrap().len());
    manifest["resources"]["user_assignments"]["count"] = json!(count);
    write_json(&manifest_path, &manifest);
    let folder_for_load = folder.clone();
    let (report, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder_for_load, admin_id, false, &[]))
        .await;
    assert!(report.ok, "{:?}", report.warnings);
    let windows: Vec<(Option<String>, Option<String>, Dec4, String)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT ro.effective_from, ro.effective_to, ro.hourly_rate, u.email
                 FROM rate_overrides ro JOIN users u ON u.id = ro.user_id
                 JOIN projects p ON p.id = ro.project_id WHERE p.name = 'People Billing' ORDER BY ro.id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(windows.len(), 4);
    let alice = windows
        .iter()
        .find(|w| w.3 == "alice@example.com" && w.2 == d("99.25"))
        .unwrap();
    assert_eq!(alice.0, None);
    assert_eq!(alice.1.as_deref(), Some("2025-06-30"));
    assert!(windows.iter().any(|w| w.3 == "alice@example.com"
        && w.2 == d("125")
        && w.0.as_deref() == Some("2025-07-01")));
    let bob = windows.iter().find(|w| w.3 == "bob@example.com").unwrap();
    assert_eq!(bob.2, d("75"));
    assert_eq!((bob.0.clone(), bob.1.clone()), (None, None));
    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn harvest_import_stores_both_taxes_in_tax_amount() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let folder = fixture();
    let (report, _tasks) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(report.ok, "warnings: {:#?}", report.warnings);
    let (id, tax_amount, tax2_amount): (i64, Dec4, Dec4) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT id, tax_amount, tax2_amount FROM invoices WHERE invoice_number = 'INV-102'",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(tax_amount, d("15.5"));
    assert_eq!(tax2_amount, d("10.5"));
    let rows = app
        .read(move |r| {
            let inv = twb_bills::store::get(r, id)?;
            let rows = twb_bills::view::tax_rows(r, &inv)?;
            Ok(rows
                .into_iter()
                .map(|row| (row.kind.to_owned(), row.tax_amount))
                .collect::<Vec<_>>())
        })
        .await;
    let first = rows
        .iter()
        .find(|(kind, _)| kind == "first")
        .map(|(_, amount)| *amount)
        .unwrap();
    let second = rows
        .iter()
        .find(|(kind, _)| kind == "second")
        .map(|(_, amount)| *amount)
        .unwrap();
    assert_eq!(first, d("5"));
    assert_eq!(second, d("10.5"));
}

#[tokio::test]
async fn harvest_declares_its_money_price_keys() {
    let app = app().await;
    let keys = app.app.registry().price_keys();
    assert!(
        !keys.contains(&"total"),
        "short common names are not price keys"
    );
    for key in [
        "tax",
        "harvest_paid",
        "owed",
        "wrong_total",
        "harvest_value",
        "local_value",
        "money_difference",
        "rate_difference_money",
        "harvest_rate",
        "local_rate",
    ] {
        assert!(keys.contains(&key), "missing price key {key}");
    }
    assert!(
        !keys.contains(&"paid"),
        "paid is the yes/no field of time entries and must not be a money key"
    );
    let cost = app.app.registry().cost_keys();
    assert!(!cost.contains(&"harvest_value"));
}

#[tokio::test]
async fn harvest_accepts_a_large_valid_fee() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let dir = copy_fixture();
    let projects_path = dir.join("projects.json");
    let mut projects = read_json(&projects_path);
    for project in projects.as_array_mut().unwrap() {
        if project["id"] == json!(404) {
            project["milestones"][0]["amount"] = json!(5000000000.0);
        }
    }
    write_json(&projects_path, &projects);
    let folder = dir.clone();
    let (report, _tasks) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(report.ok, "warnings: {:#?}", report.warnings);
    assert_eq!(report.created.fees, 1);
    let amount: Dec4 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT amount FROM project_fees ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(amount, d("5000000000"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn harvest_reads_a_resource_that_has_no_file_name_as_name_json() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let dir = copy_fixture();
    let manifest_path = dir.join("manifest.json");
    let mut manifest = read_json(&manifest_path);
    for name in ["invoices", "invoice_payments"] {
        if let Some(meta) = manifest["resources"][name].as_object_mut() {
            meta.remove("file");
        }
    }
    write_json(&manifest_path, &manifest);
    let folder = dir.clone();
    let (report, _tasks) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(report.ok, "warnings: {:#?}", report.warnings);
    assert_eq!(report.created.invoices, 3);
    assert_eq!(report.created.payments, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn an_hour_that_the_program_prices_differently_is_counted() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let folder = copy_fixture();
    let entries_path = folder.join("time_entries.json");
    let mut entries = read_json(&entries_path);
    for row in entries.as_array_mut().unwrap() {
        if row["id"] == 8 {
            // No price in the old data: the program's own rules give one.
            row["billable_rate"] = Value::Null;
        }
    }
    write_json(&entries_path, &entries);
    let folder_for_load = folder.clone();
    let (report, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder_for_load, admin_id, false, &[]))
        .await;
    assert!(report.ok, "{:?}", report.warnings);
    assert_eq!(report.rate_differences.count, 1);
    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_fresh_import_logs_and_announces_cost_rates_like_set_cost_rate() {
    use twb_core::rusqlite::params;
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET email = 'admin@example.com' WHERE id = ?1",
            params![admin_id],
        )?;
        Ok(())
    })
    .await;
    let folder = fixture();
    let (report, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(report.ok, "warnings: {:#?}", report.warnings);
    assert!(report.saved);
    assert_eq!(report.created.rates, 3);

    let rows: Vec<(Option<String>, String)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT change_description, full_new_state FROM audit_logs
                 WHERE entity_type = 'user_cost_rate' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(rows.len(), 3);
    for (description, after) in &rows {
        assert_eq!(
            description.as_deref(),
            None,
            "set_cost_rate logs no description"
        );
        let value: Value = serde_json::from_str(after).unwrap();
        assert!(
            value.is_number(),
            "set_cost_rate logs the numeric rate, not a row: {after}"
        );
    }
    let cost_events = app
        .events()
        .await
        .into_iter()
        .filter(|(name, _)| name == "cost.changed")
        .count();
    assert_eq!(cost_events, 3, "set_cost_rate announces each cost rate");
}

#[tokio::test]
async fn an_import_with_hours_logs_cost_rates_as_loaded_from_harvest() {
    use twb_core::rusqlite::params;
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET email = 'admin@example.com' WHERE id = ?1",
            params![admin_id],
        )?;
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, ?2, ?2)",
            params![admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let folder = fixture();
    let (report, _) = app
        .write(move |tx| twb_harvest::load::execute(tx, &folder, admin_id, false, &[]))
        .await;
    assert!(report.ok, "warnings: {:#?}", report.warnings);
    assert!(report.saved);
    assert_eq!(report.created.rates, 3);

    let rows: Vec<(Option<String>, String)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT change_description, full_new_state FROM audit_logs
                 WHERE entity_type = 'user_cost_rate' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(rows.len(), 3);
    for (description, after) in &rows {
        assert_eq!(description.as_deref(), Some("Loaded from Harvest"));
        let value: Value = serde_json::from_str(after).unwrap();
        assert!(value["user_id"].is_i64(), "{after}");
    }
    let cost_events = app
        .events()
        .await
        .into_iter()
        .filter(|(name, _)| name == "cost.changed")
        .count();
    assert_eq!(
        cost_events, 0,
        "import_cost_rate does not announce cost.changed"
    );
}
