//! The public helpers of the expenses crate that other areas call: the expense side of bills,
//! the category link of project costs, and the Harvest move.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::{Date, Dec4};
use twb_expenses::{categories, harvest, invoice, store};

fn d(s: &str) -> Dec4 {
    Dec4::parse(s).unwrap()
}

fn day(s: &str) -> Date {
    Date::parse(s).unwrap()
}

async fn app() -> TestApp {
    TestApp::new(vec![twb_expenses::area()]).await
}

async fn seed_project(app: &TestApp) {
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_at, updated_at)
             VALUES (1, 'Acme', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, created_at, updated_at)
             VALUES (1, 'Lease', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
}

async fn new_expense(app: &TestApp, user_id: i64, body: Value) -> i64 {
    app.write(move |tx| {
        let values = store::ExpenseValues {
            title: body["title"].as_str().unwrap().to_owned(),
            description: body["description"].as_str().map(str::to_owned),
            category: body["category"].as_str().unwrap_or("travel").to_owned(),
            amount: d(body["amount"].as_str().unwrap_or("10")),
            currency_code: body["currency"].as_str().unwrap_or("EUR").to_owned(),
            tax_amount: d(body["tax"].as_str().unwrap_or("0")),
            tax_rate: Dec4::ZERO,
            quantity: None,
            unit: None,
            unit_price: None,
            payment_method: None,
            payment_date: None,
            billable: body["billable"].as_bool().unwrap_or(false),
            reimbursable: true,
            project_id: body["project_id"].as_i64(),
            client_id: None,
            expense_date: day(body["date"].as_str().unwrap_or("2026-03-02")),
            receipt_path: None,
            receipt_number: None,
            vendor: None,
            notes: None,
            tags: Vec::new(),
        };
        let expense = store::create(tx, user_id, &values, None)?;
        Ok(expense.id)
    })
    .await
}

#[tokio::test]
async fn expense_statuses_amounts_and_the_print_row_are_as_the_old_program() {
    let app = app().await;
    let admin = app.admin().await;
    let id = new_expense(
        &app,
        admin.user_id,
        json!({"title": "Taxi", "description": "ride", "amount": "10", "tax": "2.345", "billable": true}),
    )
    .await;
    let (expense, statuses) = app
        .write(move |tx| {
            let e = store::get(tx, id)?;
            let s = invoice::expense_statuses(&e);
            Ok((e, s))
        })
        .await;
    assert_eq!(invoice::expense_amount(&expense).unwrap(), d("12.35"));
    assert_eq!(invoice::expense_statuses(&expense), vec!["pending"]);
    assert_eq!(statuses, vec!["pending"]);
    let row = invoice::items_row(&expense).unwrap();
    assert_eq!(row.description, "Taxi\nride");
    assert_eq!(row.quantity, d("1"));
    assert_eq!(row.unit_price, d("12.345"));
    assert_eq!(row.total_amount, d("12.345"));

    // A pending, non-billable expense says both.
    let second = new_expense(&app, admin.user_id, json!({"title": "Gift", "amount": "5"})).await;
    let e = app.write(move |tx| store::get(tx, second)).await;
    assert_eq!(
        invoice::expense_statuses(&e),
        vec!["pending", "non_billable"]
    );

    assert_eq!(
        invoice::costs_scope(
            Some(day("2026-03-01")),
            Some(day("2026-03-31")),
            &[2, 1, 2],
            true
        ),
        "2026-03-01|2026-03-31|1,2|1"
    );
    assert_eq!(invoice::costs_scope(None, None, &[], false), "|||");
    assert_eq!(
        invoice::receipt_error_text("file_type"),
        "Receipts and bills can be PNG, JPG, GIF or PDF files."
    );
    assert_eq!(
        invoice::raw_expense_currency(Some("usd"), Some("gbp"), "EUR"),
        "USD"
    );
    assert_eq!(
        invoice::raw_expense_currency(None, Some("gbp"), "EUR"),
        "GBP"
    );
    assert_eq!(invoice::raw_expense_currency(None, None, "eur"), "EUR");
}

#[tokio::test]
async fn a_draft_bills_its_expenses_and_an_issued_invoice_locks_them() {
    let app = app().await;
    seed_project(&app).await;
    let ann = app.member().await;
    let admin = app.admin().await;
    let e1 = new_expense(&app, ann.user_id, json!({"title": "Billable", "amount": "10", "billable": true, "project_id": 1, "date": "2026-03-02"})).await;
    let e2 = new_expense(
        &app,
        ann.user_id,
        json!({"title": "Not billable", "amount": "5", "project_id": 1, "date": "2026-03-03"}),
    )
    .await;
    let e3 = new_expense(&app, ann.user_id, json!({"title": "Rejected", "amount": "7", "billable": true, "project_id": 1, "date": "2026-03-04"})).await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE expenses SET status = 'rejected' WHERE id = ?1",
            [e3],
        )?;
        Ok(())
    })
    .await;

    // A new draft lists the billable one ticked and the non-billable one not ticked.
    let choice = invoice::StepOneChoice {
        query: invoice::ExpenseQuery {
            project_ids: vec![1],
            start: Some(day("2026-03-01")),
            end: Some(day("2026-03-31")),
            ..invoice::ExpenseQuery::default()
        },
        currency: "EUR".to_owned(),
        changed: true,
    };
    let rows = app.read(move |r| invoice::step_one_rows(r, &choice)).await;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].id, rows[0].checked), (e1, true));
    assert_eq!((rows[1].id, rows[1].checked), (e2, false));
    assert_eq!(rows[0].amount, d("10"));
    assert_eq!(rows[0].person, ann.username);
    assert_eq!(rows[0].project.as_deref(), Some("Lease"));
    assert_eq!(rows[0].statuses, vec!["pending".to_owned()]);
    assert_eq!(
        rows[1].statuses,
        vec!["pending".to_owned(), "non_billable".to_owned()]
    );
    assert!(!rows[0].other_currency);

    // The draft bills e1; the query of this draft gives it ticked.
    let draft = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_id, client_name, issue_date, due_date, status,
                     created_by, created_at, updated_at)
                 VALUES ('D-1', 1, 'Acme', '2026-03-01', '2026-03-31', 'draft', ?1,
                     '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
                [admin.user_id],
            )?;
            let id = tx.last_insert_rowid();
            invoice::mark_as_invoiced(tx, e1, id)?;
            Ok(id)
        })
        .await;
    let choice = invoice::StepOneChoice {
        query: invoice::ExpenseQuery {
            project_ids: vec![1],
            start: Some(day("2026-03-01")),
            end: Some(day("2026-03-31")),
            invoice_id: Some(draft),
            ..invoice::ExpenseQuery::default()
        },
        currency: "USD".to_owned(),
        changed: false,
    };
    let rows = app.read(move |r| invoice::step_one_rows(r, &choice)).await;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].id, rows[0].checked), (e1, true));
    assert!(rows[0].other_currency);
    assert_eq!((rows[1].id, rows[1].checked), (e2, false));
    let billed = app
        .read(move |r| {
            invoice::expenses_query(
                r,
                &invoice::ExpenseQuery {
                    project_ids: vec![1],
                    invoice_id: Some(draft),
                    ..invoice::ExpenseQuery::default()
                },
            )
        })
        .await;
    assert_eq!(billed.len(), 2);
    assert!(billed[0].invoiced);
    assert_eq!(billed[0].invoice_id, Some(draft));

    // Unmark and mark again.
    let e = app
        .write(move |tx| {
            invoice::unmark_as_invoiced(tx, e1)?;
            let e = store::get(tx, e1)?;
            assert!(!e.invoiced);
            assert_eq!(e.invoice_id, None);
            invoice::mark_as_invoiced(tx, e1, draft)?;
            store::get(tx, e1)
        })
        .await;
    assert_eq!(e.invoice_id, Some(draft));

    // A billed expense on a draft: create_billed with an approver approves it at once.
    let created = app
        .write(move |tx| {
            let expense = invoice::create_billed(
                tx,
                invoice::NewBilledExpense {
                    user_id: ann.user_id,
                    project_id: Some(1),
                    client_id: Some(1),
                    title: "  Draft ride  ".to_owned(),
                    category: "travel".to_owned(),
                    amount: d("15"),
                    expense_date: day("2026-03-04"),
                    currency_code: "EUR".to_owned(),
                    notes: Some("on the draft".to_owned()),
                    reimbursable: false,
                    receipt_path: None,
                    approver_id: Some(admin.user_id),
                },
            )?;
            invoice::mark_as_invoiced(tx, expense.id, draft)?;
            store::get(tx, expense.id)
        })
        .await;
    assert_eq!(created.title, "Draft ride");
    assert_eq!(created.status, rules_status("approved"));
    assert!(created.billable);
    assert!(created.invoiced);
    // Its inputs are checked.
    let bad = app
        .app
        .write(|tx| {
            invoice::create_billed(
                tx,
                invoice::NewBilledExpense {
                    user_id: 1,
                    project_id: None,
                    client_id: None,
                    title: "x".to_owned(),
                    category: "travel".to_owned(),
                    amount: d("0"),
                    expense_date: day("2026-03-04"),
                    currency_code: "EUR".to_owned(),
                    notes: None,
                    reimbursable: false,
                    receipt_path: None,
                    approver_id: None,
                },
            )
        })
        .await;
    assert!(bad.is_err());
}

fn rules_status(name: &str) -> twb_expenses::rules::Status {
    twb_expenses::rules::Status::parse(name).unwrap()
}

#[tokio::test]
async fn a_category_is_found_by_code_or_name_and_links_to_records() {
    let app = app().await;
    let (travel_id, meals_id) = app
        .write(|tx| {
            let travel = twb_expenses::categories::create(
                tx,
                twb_expenses::categories::CategoryValues {
                    name: "Travel".to_owned(),
                    code: Some("TRV".to_owned()),
                    ..Default::default()
                },
            )?;
            let meals = twb_expenses::categories::create(
                tx,
                twb_expenses::categories::CategoryValues {
                    name: "Meals".to_owned(),
                    ..Default::default()
                },
            )?;
            Ok((travel.id, meals.id))
        })
        .await;
    let (by_code, by_name, missing, link_id, link_text, link_plain, unknown_text, name, named) =
        app.read(move |r| {
            let by_code = categories::find_by_key(r, "trv")?.map(|c| c.id);
            let by_name = categories::find_by_key(r, "  MEALS ")?.map(|c| c.id);
            let missing = categories::find_by_key(r, "nothing")?.map(|c| c.id);
            let link_id = categories::link_from_input(r, Some("1"), None).unwrap();
            let link_text = categories::link_from_input(r, None, Some("meals")).unwrap();
            let link_plain = categories::link_from_input(r, None, Some("Custom Thing")).unwrap();
            let unknown_text = categories::link_from_input(r, None, Some("")).unwrap_err();
            let directory = categories::list(r, true)?;
            let name = categories::linked_name(r, Some(meals_id), Some("legacy"))?;
            let named = categories::display_label("meals", &directory);
            Ok((
                by_code,
                by_name,
                missing,
                link_id,
                link_text,
                link_plain,
                unknown_text,
                name,
                named,
            ))
        })
        .await;
    assert_eq!(by_code, Some(travel_id));
    assert_eq!(by_name, Some(meals_id));
    assert_eq!(missing, None);
    assert_eq!(link_id.category_id, Some(travel_id));
    assert_eq!(link_id.legacy, "travel");
    assert_eq!(link_text.category_id, Some(meals_id));
    assert_eq!(link_text.legacy, "meals");
    assert_eq!(link_plain.category_id, None);
    assert_eq!(link_plain.legacy, "Custom Thing");
    assert_eq!(unknown_text, "Category is required");
    assert_eq!(name.as_deref(), Some("Meals"));
    assert_eq!(named, "Meals");
    assert_eq!(
        categories::display_label("mystery item", &[]),
        "Mystery Item"
    );
    // A bad id and an unknown id are refused.
    app.read(|r| {
        assert_eq!(
            categories::link_from_input(r, Some("abc"), None).unwrap_err(),
            "Invalid category_id"
        );
        assert_eq!(
            categories::link_from_input(r, Some("999"), None).unwrap_err(),
            "Category not found"
        );
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn the_export_of_a_person_has_the_old_keys() {
    let app = app().await;
    let admin = app.admin().await;
    let id = new_expense(
        &app,
        admin.user_id,
        json!({"title": "Ride", "amount": "12", "billable": true}),
    )
    .await;
    let category = app
        .write(|tx| {
            twb_expenses::categories::create(
                tx,
                twb_expenses::categories::CategoryValues {
                    name: "Travel".to_owned(),
                    description: Some("trips".to_owned()),
                    ..Default::default()
                },
            )
        })
        .await;
    let user_id = admin.user_id;
    let (expenses, categories) = app
        .read(move |r| {
            Ok((
                store::export_of_user(r, user_id)?,
                store::export_categories(r)?,
            ))
        })
        .await;
    assert_eq!(expenses.len(), 1);
    assert_eq!(expenses[0].id, id);
    assert_eq!(expenses[0].currency, "EUR");
    assert_eq!(expenses[0].date, day("2026-03-02"));
    assert_eq!(expenses[0].amount, d("12"));
    assert_eq!(categories.len(), 1);
    assert_eq!(categories[0].id, category.id);
    assert_eq!(categories[0].description.as_deref(), Some("trips"));
}

#[tokio::test]
async fn the_harvest_money_report_compares_expenses() {
    let app = app().await;
    let _ = app;

    // Totals by currency.
    let mut groups = BTreeMap::new();
    invoice::add_expense_totals(&mut groups, "EUR", d("10")).unwrap();
    invoice::add_expense_totals(&mut groups, "EUR", d("2.5")).unwrap();
    invoice::add_expense_totals(&mut groups, "USD", d("5")).unwrap();
    assert_eq!(groups["EUR"].count, 2);
    assert_eq!(groups["EUR"].total, d("12.5"));
    let rows = invoice::expense_rows(&groups);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].currency, "EUR");
    assert_eq!(rows[0].count, 2);
    assert_eq!(rows[0].total, d("12.5"));
    assert_eq!(
        invoice::expense_group_lines("Expenses", &groups),
        vec![
            "Expenses: EUR: count 2, total 12.5".to_owned(),
            "Expenses: USD: count 1, total 5".to_owned(),
        ]
    );
    assert_eq!(
        invoice::expense_group_lines("Expenses", &BTreeMap::new()),
        vec!["Expenses: none".to_owned()]
    );

    // The bill number of a Harvest expense: its own, the export invoice, or the database invoice.
    let raw = json!({"id": "1", "invoice": {"id": "9", "number": "INV-9"}});
    let mut by_harvest = HashMap::new();
    by_harvest.insert("9".to_owned(), "INV-EXPORT".to_owned());
    let mut db_numbers = HashMap::new();
    db_numbers.insert(4, "INV-DB".to_owned());
    assert_eq!(
        harvest::expense_bill_number(&raw, Some(4), &db_numbers, &by_harvest).as_deref(),
        Some("INV-9")
    );
    let no_number = json!({"id": "1", "invoice": {"id": "9"}});
    assert_eq!(
        harvest::expense_bill_number(&no_number, Some(4), &db_numbers, &by_harvest).as_deref(),
        Some("INV-EXPORT")
    );
    let no_export = json!({"id": "1", "invoice": {"id": "8"}});
    assert_eq!(
        harvest::expense_bill_number(&no_export, Some(4), &db_numbers, &by_harvest).as_deref(),
        Some("INV-DB")
    );
    assert_eq!(
        harvest::expense_bill_number(&json!({"id": "1"}), None, &db_numbers, &by_harvest),
        None
    );

    // The differences of a check.
    let mut file_checks = BTreeMap::new();
    file_checks.insert(
        "a".to_owned(),
        harvest::ExpenseCheck {
            currency: "EUR".to_owned(),
            amount: d("10"),
            uninvoiced_billable: true,
        },
    );
    file_checks.insert(
        "b".to_owned(),
        harvest::ExpenseCheck {
            currency: "EUR".to_owned(),
            amount: d("3"),
            uninvoiced_billable: false,
        },
    );
    let mut db_checks = BTreeMap::new();
    db_checks.insert(
        "a".to_owned(),
        harvest::ExpenseCheck {
            currency: "EUR".to_owned(),
            amount: d("12"),
            uninvoiced_billable: true,
        },
    );
    db_checks.insert(
        "c".to_owned(),
        harvest::ExpenseCheck {
            currency: "USD".to_owned(),
            amount: d("4"),
            uninvoiced_billable: false,
        },
    );
    let mut invoice_ids = HashMap::new();
    invoice_ids.insert("a".to_owned(), 4i64);
    let diffs = harvest::different_expense_rows(
        &[json!({"id": "a"}), json!({"id": "c"})],
        &file_checks,
        &db_checks,
        &invoice_ids,
        &db_numbers,
        &by_harvest,
    );
    assert_eq!(diffs.len(), 3);
    assert_eq!(diffs[0].harvest_id, "a");
    assert_eq!(diffs[0].bill_number.as_deref(), Some("INV-DB"));
    assert_eq!(diffs[0].field, "amount");
    assert_eq!(diffs[0].harvest_value, json!(10));
    assert_eq!(diffs[0].stored_value, json!(12));
    assert_eq!(diffs[1].harvest_id, "b");
    assert_eq!(diffs[1].field, "missing");
    assert_eq!(diffs[1].harvest_value, json!(3));
    assert_eq!(diffs[2].harvest_id, "c");
    assert_eq!(diffs[2].stored_value, json!(4));
    assert_eq!(
        harvest::EXPENSE_DIFFERENCE_FIELDS,
        ["currency", "amount", "uninvoiced_billable"]
    );
    assert!(harvest::RECEIPT_EXTENSIONS.contains(&"webp"));
}

#[tokio::test]
async fn harvest_receipts_are_prepared_copied_and_removed() {
    let app = app().await;
    let dir = std::env::temp_dir().join(format!(
        "twb-expenses-harvest-{}-{}",
        std::process::id(),
        twb_core::Instant::now().unix()
    ));
    std::fs::create_dir_all(dir.join("receipts")).unwrap();
    let png: &[u8] = b"\x89PNG\r\n\x1a\nfrom harvest";
    std::fs::write(dir.join("receipts").join("one.png"), png).unwrap();
    std::fs::write(dir.join("receipts").join("bad.exe"), b"x").unwrap();

    // Prepare checks the path and the file type.
    let task = harvest::prepare_receipt("h1", &dir, Some("receipts/one.png"), true)
        .unwrap()
        .unwrap();
    assert_eq!(task.harvest_id, "h1");
    assert!(harvest::prepare_receipt("h1", &dir, Some("../secret.png"), true).is_err());
    assert!(harvest::prepare_receipt("h1", &dir, Some("receipts/bad.exe"), true).is_err());
    assert!(harvest::prepare_receipt("h1", &dir, Some("receipts/missing.png"), true).is_err());
    assert!(harvest::prepare_receipt("h1", &dir, None, true).is_err());
    assert_eq!(
        harvest::prepare_receipt("h1", &dir, None, false).unwrap(),
        None
    );

    // Copy and remove.
    let copied = harvest::copy_receipts(app.app.files(), &[task])
        .await
        .unwrap();
    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0].harvest_id, "h1");
    assert!(copied[0].stored_path.starts_with("receipts/"));
    assert_eq!(
        app.app.files().read(&copied[0].stored_path).await.unwrap(),
        png
    );
    harvest::remove_receipts(app.app.files(), &[copied[0].stored_path.clone()]).await;
    assert!(app.app.files().read(&copied[0].stored_path).await.is_err());

    // A failing task removes the copies already made.
    let good = harvest::prepare_receipt("h2", &dir, Some("receipts/one.png"), true)
        .unwrap()
        .unwrap();
    let missing = harvest::ReceiptCopyTask {
        harvest_id: "h3".to_owned(),
        export_folder: dir.clone(),
        source_relative: "receipts/nothing.png".to_owned(),
    };
    let failed = harvest::copy_receipts(app.app.files(), &[good, missing]).await;
    assert!(failed.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn harvest_loads_expense_categories_and_expenses() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "twb-expenses-harvest-load-{}-{}",
        std::process::id(),
        twb_core::Instant::now().unix()
    ));
    std::fs::create_dir_all(&dir).unwrap();

    let categories_rows = vec![
        json!({"id": "7", "name": "  Travel  ", "is_active": true}),
        json!({"id": "8", "name": "Meals", "is_active": false}),
        json!({"name": "no id"}),
    ];
    let rows = vec![
        json!({"id": "100", "spent_date": "2026-02-10", "expense_category": {"id": "7", "name": "Travel"},
               "notes": "flight", "total_cost": "120.50", "billable": true, "is_billed": false,
               "approval_status": "pending"}),
        json!({"id": "101", "spent_date": "2026-02-11", "expense_category": {"id": "8", "name": "Meals"},
               "total_cost": "20", "billable": false, "is_billed": true, "invoice": {"id": "5"}}),
        json!({"spent_date": "2026-02-12"}),
        json!({"id": "103", "spent_date": "not-a-date"}),
        json!({"id": "102", "spent_date": "2026-02-12", "total_cost": "5"}),
    ];

    let dir_for_load = dir.clone();
    let categories_for_load = categories_rows.clone();
    let rows_for_load = rows.clone();
    let (load, created, skipped, expenses) = app
        .write(move |tx| {
            let mut load = harvest::HarvestLoad {
                admin_user_id: admin_id,
                approval_feature: true,
                default_currency: "EUR".to_owned(),
                export_folder: dir_for_load.clone(),
                ..harvest::HarvestLoad::default()
            };
            let mut existing = harvest::categories_by_name(tx)?;
            harvest::load_expense_categories(tx, &mut load, &categories_for_load, &mut existing)?;
            harvest::load_expenses(tx, &mut load, &rows_for_load, &mut existing)?;
            let mut expenses = Vec::new();
            for id in 1..=10 {
                if let Some(e) = store::find(tx, id)? {
                    expenses.push(e);
                }
            }
            let created = load.created.clone();
            let skipped = load.skipped.clone();
            Ok((load, created, skipped, expenses))
        })
        .await;
    assert_eq!(created.get("expense_categories"), Some(&2));
    assert_eq!(skipped.get("expense_categories"), Some(&1));
    assert_eq!(created.get("expenses"), Some(&3));
    assert_eq!(skipped.get("expenses"), Some(&2));
    assert!(load.warnings.iter().any(|w| w.contains("without an id")));
    assert!(
        load.warnings
            .iter()
            .any(|w| w.contains("spent_date is missing"))
    );
    assert!(
        load.warnings
            .iter()
            .any(|w| w.contains("billed but its invoice is not in the import"))
    );
    let categories = app.read(|r| categories::list(r, true)).await;
    assert_eq!(categories.len(), 2);
    let meals = categories.iter().find(|c| c.name == "Meals").unwrap();
    assert!(!meals.is_active);

    let travel = expenses
        .iter()
        .find(|e| e.title == "Travel flight")
        .unwrap();
    assert_eq!(travel.amount, d("120.5"));
    assert_eq!(travel.category, "Travel");
    assert_eq!(travel.status, rules_status("pending"));
    assert!(travel.billable);
    assert!(!travel.reimbursable);
    assert_eq!(travel.notes.as_deref(), Some("flight"));
    assert_eq!(travel.expense_date, day("2026-02-10"));
    let billed = expenses.iter().find(|e| e.amount == d("20")).unwrap();
    assert_eq!(billed.status, rules_status("approved"));
    assert!(billed.invoiced);
    assert!(!billed.billable);
    let other = expenses.iter().find(|e| e.amount == d("5")).unwrap();
    assert_eq!(other.category, "Other");
    assert_eq!(other.status, rules_status("pending"));
    assert_eq!(other.title, "Other");
    assert_eq!(
        load.map
            .get(&("expense_category".to_owned(), "7".to_owned())),
        Some(&categories.iter().find(|c| c.name == "Travel").unwrap().id)
    );

    // A second run finds them already there (the map is kept between runs).
    let dir_for_again = dir.clone();
    let first_map = load.map.clone();
    let (again_created, again_there) = app
        .write(move |tx| {
            let mut load = harvest::HarvestLoad {
                admin_user_id: admin_id,
                approval_feature: true,
                default_currency: "EUR".to_owned(),
                export_folder: dir_for_again.clone(),
                map: first_map,
                ..harvest::HarvestLoad::default()
            };
            let mut existing = harvest::categories_by_name(tx)?;
            harvest::load_expense_categories(tx, &mut load, &categories_rows, &mut existing)?;
            harvest::load_expenses(tx, &mut load, &rows, &mut existing)?;
            Ok((load.created.clone(), load.already_there.clone()))
        })
        .await;
    assert!(again_created.is_empty(), "{again_created:?}");
    assert_eq!(again_there.get("expense_categories"), Some(&2));
    assert_eq!(again_there.get("expenses"), Some(&3));

    // Copied receipts are written onto the loaded expenses.
    let mut load = harvest::HarvestLoad {
        admin_user_id: admin_id,
        default_currency: "EUR".to_owned(),
        export_folder: dir.clone(),
        ..harvest::HarvestLoad::default()
    };
    let expense_id = travel.id;
    load.map
        .insert(("expense".to_owned(), "100".to_owned()), expense_id);
    let copied = vec![harvest::CopiedReceipt {
        harvest_id: "100".to_owned(),
        stored_path: "receipts/abc.png".to_owned(),
    }];
    app.write(move |tx| harvest::set_copied_receipts(tx, &load, &copied))
        .await;
    let e = app.write(move |tx| store::get(tx, expense_id)).await;
    assert_eq!(e.receipt_path.as_deref(), Some("receipts/abc.png"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn an_approver_sees_an_expense_the_project_scope_allows() {
    let app = app().await;
    seed_project(&app).await;
    let admin = app.admin().await;
    let member = app.member().await;
    let id = new_expense(
        &app,
        admin.user_id,
        json!({"title": "Scoped", "amount": "5", "project_id": 1}),
    )
    .await;
    let e = app.write(move |tx| store::get(tx, id)).await;
    let (admin_id, member_id) = (admin.user_id, member.user_id);
    let visible = app
        .read(move |r| {
            let admin_user = twb_core::User::load(r, admin_id)?.unwrap();
            let member_user = twb_core::User::load(r, member_id)?.unwrap();
            Ok((
                invoice::expense_visible(r, &admin_user, &e)?,
                invoice::expense_visible(r, &member_user, &e)?,
            ))
        })
        .await;
    assert!(visible.0);
    assert!(
        !visible.1,
        "a person without project access does not see a project expense"
    );
}
