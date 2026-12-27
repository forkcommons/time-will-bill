//! The doors of expenses and expense categories, through the real API.

use twb_core::axum::http::Method;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/expenses";
const CATS: &str = "/api/v1/expense-categories";

async fn app() -> TestApp {
    TestApp::new(vec![twb_expenses::area()]).await
}

async fn seed_project(app: &TestApp) {
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_at, updated_at, custom_fields)
             VALUES (1, 'Acme', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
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

async fn seed_invoice(app: &TestApp, created_by: i64, number: &str, status: &str) -> i64 {
    let number = number.to_owned();
    let status = status.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_id, client_name, issue_date, due_date, status,
                 created_by, created_at, updated_at)
             VALUES (?1, 1, 'Acme', '2026-03-01', '2026-03-31', ?2, ?3, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            twb_core::rusqlite::params![number, status, created_by],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn new_expense(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["expense"].clone()
}

fn base_expense() -> Value {
    json!({
        "title": "Taxi to the airport",
        "category": "travel",
        "amount": "42.50",
        "tax_amount": "8.50",
        "expense_date": "2026-03-02",
        "description": "  ride  ",
        "vendor": "  City Taxi  ",
        "tags": ["client", " urgent "],
        "billable": true,
        "payment_method": "credit_card",
    })
}

async fn multipart(
    fields: &[(&str, &str)],
    file: Option<(&str, &str, &str, &[u8])>,
) -> (String, Vec<u8>) {
    let boundary = "----twbexpensesboundary";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    if let Some((name, filename, kind, bytes)) = file {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {kind}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn an_expense_is_created_listed_changed_and_deleted() {
    let app = app().await;
    seed_project(&app).await;
    let ann = app.member().await;
    let expense = new_expense(
        &ann,
        json!({
            "title": "  Taxi  ",
            "category": "travel",
            "amount": "42.50",
            "tax_amount": "8.50",
            "expense_date": "2026-03-02",
            "description": "  ride  ",
            "vendor": "  City Taxi  ",
            "tags": ["client", " urgent "],
            "billable": true,
            "reimbursable": true,
            "project_id": 1,
            "client_id": 1,
            "payment_method": "credit_card",
            "payment_date": "2026-03-03",
            "receipt_number": "R-1",
            "notes": "  to the gate  ",
        }),
    )
    .await;
    let id = expense["id"].as_i64().unwrap();
    // A member without see_prices sees the money of the expense they just entered.
    assert_eq!(expense["amount"], json!(42.5));
    assert_eq!(expense["total_amount"], json!(51));
    assert_eq!(expense["status"], "pending");
    assert_eq!(expense["user_id"], ann.user_id);

    let admin = app.admin().await;
    let full = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(full.status, 200, "{}", full.json);
    let e = &full.json["expense"];
    assert_eq!(e["title"], "Taxi");
    assert_eq!(e["description"], "ride");
    assert_eq!(e["vendor"], "City Taxi");
    assert_eq!(e["notes"], "to the gate");
    assert_eq!(e["amount"], json!(42.5));
    assert_eq!(e["tax_amount"], json!(8.5));
    assert_eq!(e["total_amount"], json!(51));
    assert_eq!(e["currency_code"], "EUR");
    assert_eq!(e["tags"], json!(["client", "urgent"]));
    assert_eq!(e["billable"], true);
    assert_eq!(e["reimbursable"], true);
    assert_eq!(e["payment_date"], "2026-03-03");
    assert_eq!(e["project"], "Lease");
    assert_eq!(e["client"], "Acme");
    assert_eq!(e["user"], ann.username);
    assert_eq!(e["expense_date"], "2026-03-02");
    assert_eq!(e["invoiced"], false);
    assert_eq!(e["reimbursed"], false);

    // The list: alias expenses, pagination, total and filters.
    let list = admin.get(BASE).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["expenses"], list.json["items"]);
    assert_eq!(list.json["total_amount"], json!(51));
    assert_eq!(list.json["pagination"]["pages"], 1);
    assert_eq!(list.json["pagination"]["has_next"], false);
    let by_search = ann.get(&format!("{BASE}?q=gate")).await;
    assert_eq!(by_search.json["total"], 1);
    assert_eq!(ann.get(&format!("{BASE}?q=nothing")).await.json["total"], 0);
    assert_eq!(
        ann.get(&format!("{BASE}?status=pending&category=travel&project_id=1&client_id=1&billable=true&reimbursable=true&start_date=2026-03-01&end_date=2026-03-03"))
            .await
            .json["total"],
        1
    );
    assert_eq!(
        ann.get(&format!("{BASE}?status=approved")).await.json["total"],
        0
    );
    assert_eq!(
        ann.get(&format!("{BASE}?billable=false")).await.json["total"],
        0
    );
    assert_eq!(
        ann.get(&format!("{BASE}?start_date=2026-03-03")).await.json["total"],
        0
    );
    let sorted = admin.get(&format!("{BASE}?sort=-amount")).await;
    assert_eq!(sorted.status, 200);

    // Update a few fields; omitted fields stay.
    let reply = ann
        .patch(
            &format!("{BASE}/{id}"),
            json!({"title": "Taxi home", "amount": "50", "payment_date": null}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Expense updated successfully");
    let after = admin.get(&format!("{BASE}/{id}")).await.json;
    assert_eq!(after["expense"]["title"], "Taxi home");
    assert_eq!(after["expense"]["amount"], json!(50));
    assert_eq!(after["expense"]["payment_date"], Value::Null);
    assert_eq!(after["expense"]["vendor"], "City Taxi");
    assert_eq!(after["expense"]["total_amount"], json!(58.5));

    // PUT works as PATCH.
    let reply = ann
        .put(&format!("{BASE}/{id}"), json!({"description": null}))
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        admin.get(&format!("{BASE}/{id}")).await.json["expense"]["description"],
        Value::Null
    );

    // The API v1 DELETE is a soft delete (the expense becomes rejected).
    let reply = ann.delete(&format!("{BASE}/{id}")).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["message"], "Expense rejected successfully");
    assert_eq!(
        admin.get(&format!("{BASE}/{id}")).await.json["expense"]["status"],
        "rejected"
    );
    // The screen delete removes the row.
    let reply = ann.post(&format!("{BASE}/{id}/delete"), json!({})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["message"], "Expense deleted successfully");
    assert_eq!(admin.get(&format!("{BASE}/{id}")).await.status, 404);

    // The changes are in the activity log and the events.
    let names: Vec<String> = app
        .events()
        .await
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(names.contains(&"expense.created".to_owned()), "{names:?}");
    assert!(names.contains(&"expense.updated".to_owned()), "{names:?}");
    assert!(names.contains(&"expense.rejected".to_owned()), "{names:?}");
    assert!(names.contains(&"expense.deleted".to_owned()), "{names:?}");
    let actions: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'expense' ORDER BY id",
            )?;
            Ok(q.query_map([], |row| row.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(actions.first().map(String::as_str), Some("created"));
    assert_eq!(actions.last().map(String::as_str), Some("deleted"));
}

#[tokio::test]
async fn a_wrong_expense_is_refused() {
    let app = app().await;
    let ann = app.member().await;
    let missing = ann
        .post(BASE, json!({"title": "", "category": "travel"}))
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(
        missing.json["error"],
        "Missing required fields: title, amount, expense_date"
    );
    // The price filter of the area turns an error field named amount to null for a person without
    // see_prices; a person who sees prices gets the message at the field.
    let seer = app.with_permissions(&["see_prices"]).await;
    let missing_fields = seer
        .post(BASE, json!({"title": "", "category": "travel"}))
        .await;
    assert!(missing_fields.json["fields"]["amount"].is_string());
    for body in [
        json!({"title": "x", "category": "travel", "amount": "0", "expense_date": "2026-03-02"}),
        json!({"title": "x", "category": "travel", "amount": "-5", "expense_date": "2026-03-02"}),
        json!({"title": "x", "category": "travel", "amount": "lots", "expense_date": "2026-03-02"}),
        json!({"title": "x", "category": "travel", "amount": "5", "expense_date": "02/03/2026"}),
        json!({"title": "x", "category": "travel", "amount": "5", "expense_date": "2026-03-02", "project_id": 99}),
        json!({"title": "x", "category": "travel", "amount": "5", "expense_date": "2026-03-02", "client_id": 99}),
        json!({"title": "x", "category": "travel", "amount": "5", "expense_date": "2026-03-02", "currency_code": "EURO"}),
        json!({"title": "x", "category": "travel", "amount": "5", "expense_date": "2026-03-02", "billable": "maybe"}),
        json!({"title": "x", "category": "travel", "amount": "5", "expense_date": "2026-03-02", "payment_date": "tomorrow"}),
    ] {
        let reply = ann.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
    }
    assert_eq!(ann.get(BASE).await.json["total"], 0);
    for query in ["status=done", "start_date=02/03/2026", "billable=perhaps"] {
        let reply = ann.get(&format!("{BASE}?{query}")).await;
        assert_eq!(reply.status, 400, "{query}");
    }
    assert_eq!(ann.get(&format!("{BASE}/x")).await.status, 404);
    let id = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        ann.patch(&format!("{BASE}/{id}"), json!({"amount": "0"}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.patch(&format!("{BASE}/{id}"), json!({"title": ""}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.patch(&format!("{BASE}/{id}"), json!({"expense_date": "nope"}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.post(
            &format!("{BASE}/bulk-status"),
            json!({"expense_ids": [id], "status": "done"})
        )
        .await
        .status,
        400
    );
    // Workflow fields cannot be set through create or update.
    let admin = app.admin().await;
    ann.patch(
        &format!("{BASE}/{id}"),
        json!({"status": "approved", "reimbursed": true, "invoiced": true}),
    )
    .await;
    let e = admin.get(&format!("{BASE}/{id}")).await.json;
    assert_eq!(e["expense"]["status"], "pending");
    assert_eq!(e["expense"]["reimbursed"], false);
    assert_eq!(e["expense"]["invoiced"], false);
}

#[tokio::test]
async fn a_person_sees_only_their_own_expenses_and_approvers_see_all() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let id = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    let admin = app.admin().await;
    let manager = app.manager().await;
    let path = format!("{BASE}/{id}");

    // Another person cannot see, change or delete it: 404.
    assert_eq!(bob.get(&path).await.status, 404);
    assert_eq!(bob.patch(&path, json!({"title": "mine"})).await.status, 404);
    assert_eq!(
        bob.post(&format!("{BASE}/{id}/delete"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(bob.delete(&path).await.status, 404);
    assert_eq!(bob.get(BASE).await.json["total"], 0);
    assert_eq!(
        bob.get(&format!("{BASE}?user_id={}", ann.user_id))
            .await
            .status,
        403
    );

    // An administrator sees all and filters by user.
    assert_eq!(admin.get(&path).await.status, 200);
    assert_eq!(admin.get(BASE).await.json["total"], 1);
    assert_eq!(
        admin
            .get(&format!("{BASE}?user_id={}", bob.user_id))
            .await
            .json["total"],
        0
    );
    // An approver sees pending expenses in the approvals list, not in the own list.
    assert_eq!(manager.get(BASE).await.json["total"], 0);
    let approvals = manager.get(&format!("{BASE}/approvals")).await;
    assert_eq!(approvals.status, 200, "{}", approvals.json);
    assert_eq!(approvals.json["total"], 1);
    assert_eq!(approvals.json["expenses"][0]["id"], id);
    assert_eq!(manager.get(&path).await.status, 200);
    // A plain member cannot open the approvals list.
    assert_eq!(bob.get(&format!("{BASE}/approvals")).await.status, 403);
    // The pending count is for approvers only.
    assert_eq!(
        manager.get(&format!("{BASE}/pending-count")).await.json["pending_expense_approvals"],
        1
    );
    assert_eq!(
        bob.get(&format!("{BASE}/pending-count")).await.json["pending_expense_approvals"],
        0
    );

    // A person who approved an expense still sees it after the approval.
    let reply = manager
        .post(&format!("{BASE}/{id}/approve"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(manager.get(&path).await.status, 200);
    assert_eq!(
        manager.get(BASE).await.json["total"],
        1,
        "the own expenses and those the person approved"
    );
}

#[tokio::test]
async fn an_approver_approves_rejects_and_reimburses() {
    let app = app().await;
    let ann = app.member().await;
    let manager = app.manager().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let id = new_expense(
        &ann,
        json!({"title": "Hotel", "category": "accommodation", "amount": "100", "expense_date": "2026-03-02", "notes": "two nights"}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let path = format!("{BASE}/{id}");

    // A member and a second member cannot approve or reject.
    assert_eq!(
        ann.post(&format!("{path}/approve"), json!({})).await.status,
        403
    );
    assert_eq!(
        bob.post(&format!("{path}/approve"), json!({})).await.status,
        403
    );
    assert_eq!(
        ann.post(&format!("{path}/reject"), json!({"reason": "no"}))
            .await
            .status,
        403
    );

    // Approve with a note: it is kept after the notes.
    let reply = manager
        .post(
            &format!("{path}/approve"),
            json!({"approval_notes": "  ok by Ann  "}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Expense approved successfully");
    assert_eq!(reply.json["expense"]["status"], "approved");
    assert_eq!(reply.json["expense"]["approved_by"], manager.user_id);
    assert_eq!(
        reply.json["expense"]["notes"],
        "two nights\n\nApproval notes: ok by Ann"
    );
    // Only pending expenses are approved again.
    let again = admin.post(&format!("{path}/approve"), json!({})).await;
    assert_eq!(again.status, 400);
    assert_eq!(again.json["error"], "Only pending expenses can be approved");
    // Reject refuses a non-pending expense.
    assert_eq!(
        admin
            .post(&format!("{path}/reject"), json!({"reason": "late"}))
            .await
            .status,
        400
    );

    // Only an administrator marks an expense reimbursed.
    assert_eq!(
        manager
            .post(&format!("{path}/reimburse"), json!({}))
            .await
            .status,
        403
    );
    let reply = admin.post(&format!("{path}/reimburse"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Expense marked as reimbursed");
    assert_eq!(reply.json["expense"]["status"], "reimbursed");
    assert_eq!(reply.json["expense"]["reimbursed"], true);
    assert!(reply.json["expense"]["reimbursed_at"].is_string());
    // Only approved expenses are marked reimbursed.
    assert_eq!(
        admin
            .post(&format!("{path}/reimburse"), json!({}))
            .await
            .status,
        400
    );

    // Reject needs a reason and sets the approver and the reason.
    let second = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    let path2 = format!("{BASE}/{second}");
    let no_reason = manager
        .post(&format!("{path2}/reject"), json!({"reason": "  "}))
        .await;
    assert_eq!(no_reason.status, 400);
    assert!(no_reason.json["fields"]["reason"].is_string());
    let rejected = manager
        .post(
            &format!("{path2}/reject"),
            json!({"rejection_reason": "not for work"}),
        )
        .await;
    assert_eq!(rejected.status, 200, "{}", rejected.json);
    assert_eq!(rejected.json["expense"]["status"], "rejected");
    assert_eq!(rejected.json["expense"]["rejection_reason"], "not for work");
    assert_eq!(rejected.json["expense"]["approved_by"], manager.user_id);

    // An expense that is not reimbursable cannot be marked so.
    let third = new_expense(
        &ann,
        json!({"title": "Gift", "category": "other", "amount": "20", "expense_date": "2026-03-02", "reimbursable": false}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    manager
        .post(&format!("{BASE}/{third}/approve"), json!({}))
        .await;
    let reply = admin
        .post(&format!("{BASE}/{third}/reimburse"), json!({}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "This expense is not marked as reimbursable"
    );

    // Bulk approve approves only the pending ones.
    let fourth = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    let reply = manager
        .post(
            &format!("{BASE}/bulk-approve"),
            json!({"expense_ids[]": [fourth, second, third]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["approved"], 1);
    assert_eq!(
        admin.get(&format!("{BASE}/{fourth}")).await.json["expense"]["status"],
        "approved"
    );

    // Bulk status changes the status of the own rows; a member cannot change another's.
    let reply = ann
        .post(
            &format!("{BASE}/bulk-status"),
            json!({"expense_ids": [fourth], "status": "pending"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated_count"], 1);
    assert_eq!(
        admin.get(&format!("{BASE}/{fourth}")).await.json["expense"]["status"],
        "pending"
    );
    let reply = bob
        .post(
            &format!("{BASE}/bulk-status"),
            json!({"expense_ids": [fourth], "status": "approved"}),
        )
        .await;
    assert_eq!(reply.json["updated_count"], 0);
    assert_eq!(reply.json["skipped_count"], 1);

    // Approve the fourth again so the member cannot delete it.
    manager
        .post(&format!("{BASE}/{fourth}/approve"), json!({}))
        .await;
    // Bulk delete deletes the own rows and skips the approved or invoiced ones of a member.
    let fifth = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    let reply = ann
        .post(
            &format!("{BASE}/bulk-delete"),
            json!({"expense_ids": [fifth, fourth]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["deleted_count"], 1);
    assert_eq!(reply.json["skipped_count"], 1);
    assert_eq!(admin.get(&format!("{BASE}/{fifth}")).await.status, 404);
    // An administrator deletes the approved one too.
    let reply = admin
        .post(
            &format!("{BASE}/bulk-delete"),
            json!({"expense_ids": [fourth]}),
        )
        .await;
    assert_eq!(reply.json["deleted_count"], 1);
    assert_eq!(admin.get(&format!("{BASE}/bulk-delete")).await.status, 405);
    assert_eq!(
        ann.post(&format!("{BASE}/bulk-delete"), json!({}))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn a_person_sees_their_own_money_and_categories_and_budgets_stay_hidden() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let id = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    let admin = app.admin().await;
    admin
        .post(
            CATS,
            json!({"name": "Travel", "monthly_budget": "500", "budget_threshold_percent": 80}),
        )
        .await;

    // A member without see_prices sees the money of their own rows: list, one row, total and CSV.
    let list = ann.get(BASE).await;
    assert_eq!(list.json["items"][0]["amount"], json!(42.5));
    assert_eq!(list.json["items"][0]["tax_amount"], json!(8.5));
    assert_eq!(list.json["items"][0]["total_amount"], json!(51));
    assert_eq!(list.json["total_amount"], json!(51));
    let one = ann.get(&format!("{BASE}/{id}")).await;
    assert_eq!(one.status, 200);
    assert_eq!(one.json["expense"]["amount"], json!(42.5));
    assert_eq!(one.json["expense"]["total_amount"], json!(51));
    assert!(ann.get(&format!("{BASE}?sort=amount")).await.status == 400);
    // Expense categories hold budgets: those stay hidden.
    let cats = ann.get(CATS).await;
    assert_eq!(
        cats.json["expense_categories"][0]["monthly_budget"],
        Value::Null
    );
    assert_eq!(cats.json["expense_categories"][0]["spent"], Value::Null);
    assert_eq!(
        cats.json["expense_categories"][0]["utilization_percent"],
        Value::Null
    );

    // The CSV of a member without see_prices has the money of their own rows.
    let csv = ann.get(&format!("{BASE}/export")).await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    let header = text.lines().next().unwrap();
    assert!(header.starts_with('\u{feff}'), "{header:?}");
    assert!(
        header.contains("Amount") && header.contains("Tax") && header.contains("Total"),
        "{header}"
    );
    assert!(header.contains("Title") && header.contains("Notes"));
    assert!(text.contains("42.5,8.5,51"), "{text}");

    // Another member without see_prices cannot see the row or the money.
    assert_eq!(bob.get(&format!("{BASE}/{id}")).await.status, 404);
    let bobs = bob.get(BASE).await;
    assert_eq!(bobs.json["total"], 0);
    assert_eq!(bobs.json["total_amount"], json!(0));
    let bob_csv = bob.get(&format!("{BASE}/export")).await.text();
    assert!(!bob_csv.contains("42.5"), "{bob_csv}");

    // A person with see_prices sees all: the amount and the category budget.
    let seer = app.with_permissions(&["see_prices"]).await;
    let seer_id = seer.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE expenses SET user_id = ?1 WHERE id = ?2",
            twb_core::rusqlite::params![seer_id, id],
        )?;
        Ok(())
    })
    .await;
    let one = seer.get(&format!("{BASE}/{id}")).await;
    assert_eq!(one.json["expense"]["amount"], json!(42.5));
    assert_eq!(one.json["expense"]["total_amount"], json!(51));
    let cats = seer.get(CATS).await;
    assert_eq!(
        cats.json["expense_categories"][0]["monthly_budget"],
        json!(500)
    );
    let csv = seer.get(&format!("{BASE}/export")).await.text();
    assert!(csv.contains("Amount,Tax,Total"), "{csv}");
    assert!(csv.contains("42.5,8.5,51"), "{csv}");

    // An administrator sees them and sorts by amount.
    let sorted = admin.get(&format!("{BASE}?sort=-amount")).await;
    assert_eq!(sorted.status, 200);
    assert_eq!(sorted.json["items"][0]["amount"], json!(42.5));
}

#[tokio::test]
async fn an_approver_sees_what_they_approve_and_the_owner_sees_it_again() {
    let app = app().await;
    let ann = app.member().await;
    let approver = app
        .with_permissions(&["view_own_projects", "view_all_time_entries"])
        .await;
    let other = app.member().await;
    let id = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    // The approver sees the pending row and its money on the approvals door and on the row.
    let pending = approver.get(&format!("{BASE}/approvals")).await;
    assert_eq!(pending.status, 200, "{}", pending.json);
    assert_eq!(pending.json["total"], 1);
    assert_eq!(pending.json["items"][0]["amount"], json!(42.5));
    assert_eq!(pending.json["items"][0]["total_amount"], json!(51));
    let one = approver.get(&format!("{BASE}/{id}")).await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(one.json["expense"]["amount"], json!(42.5));
    // A different member with no rights to approve sees neither the row nor its money.
    assert_eq!(other.get(&format!("{BASE}/{id}")).await.status, 404);
    // After approving, the approver still sees the row they approved; another approver does not.
    approver
        .post(&format!("{BASE}/{id}/approve"), json!({}))
        .await;
    let approved = approver.get(&format!("{BASE}/{id}")).await;
    assert_eq!(approved.status, 200);
    assert_eq!(approved.json["expense"]["total_amount"], json!(51));
    let another = app
        .with_permissions(&["view_own_projects", "approve_expenses"])
        .await;
    assert_eq!(another.get(&format!("{BASE}/{id}")).await.status, 404);
    // The owner sees the approved row in their own list and total.
    let mine = ann.get(BASE).await;
    assert_eq!(mine.json["total"], 1);
    assert_eq!(mine.json["total_amount"], json!(51));
}

#[tokio::test]
async fn a_unit_priced_category_works_out_the_amount_and_keeps_its_price() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    // A category with a unit price cannot go without its unit.
    let bad = admin
        .post(CATS, json!({"name": "Mileage", "unit_price": "0.50"}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["unit"].is_string());
    let made = admin
        .post(
            CATS,
            json!({"name": "Mileage", "code": "mileage", "unit": "mile", "unit_price": "0.50"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let cat_id = made.json["expense_category"]["id"].as_i64().unwrap();
    assert_eq!(made.json["expense_category"]["unit"], "mile");
    assert_eq!(made.json["expense_category"]["unit_price"], json!(0.5));

    // The person types a quantity; the program works out the amount and keeps the price of now.
    let reply = ann
        .post(
            BASE,
            json!({
                "title": "Client visit",
                "category": "mileage",
                "quantity": "12.4000",
                "expense_date": "2026-03-02",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let first = reply.json["expense"].clone();
    assert_eq!(first["quantity"], json!(12.4));
    assert_eq!(first["unit"], "mile");
    assert_eq!(first["unit_price"], json!(0.5));
    assert_eq!(first["amount"], json!(6.2));
    let first_id = first["id"].as_i64().unwrap();
    // Without a quantity the door says which field is missing.
    let missing = ann
        .post(
            BASE,
            json!({"title": "No amount", "category": "mileage", "expense_date": "2026-03-02"}),
        )
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);

    // A later change of the category price changes nothing old.
    let changed = admin
        .put(
            &format!("{CATS}/{cat_id}"),
            json!({"unit": "mile", "unit_price": "0.75"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let old = ann.get(&format!("{BASE}/{first_id}")).await;
    assert_eq!(old.json["expense"]["unit_price"], json!(0.5));
    assert_eq!(old.json["expense"]["amount"], json!(6.2));
    // Editing an old row (its notes or its quantity) keeps its own price.
    let edited = ann
        .put(
            &format!("{BASE}/{first_id}"),
            json!({"notes": "new note", "quantity": "10", "category": "mileage"}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["expense"]["unit_price"], json!(0.5));
    assert_eq!(edited.json["expense"]["amount"], json!(5));
    // A new expense takes the new price; the amount is rounded once to the currency.
    let second = ann
        .post(
            BASE,
            json!({
                "title": "Second trip",
                "category": "mileage",
                "quantity": "1.005",
                "expense_date": "2026-03-03",
            }),
        )
        .await;
    assert_eq!(second.status, 201, "{}", second.json);
    assert_eq!(second.json["expense"]["unit_price"], json!(0.75));
    assert_eq!(second.json["expense"]["amount"], json!(0.75));
    // A quantity that times the price lands between two cents is rounded half up.
    let odd = admin
        .put(
            &format!("{CATS}/{cat_id}"),
            json!({"unit": "night", "unit_price": "2.5"}),
        )
        .await;
    assert_eq!(odd.status, 200, "{}", odd.json);
    let round = ann
        .post(
            BASE,
            json!({"title": "Odd", "category": "mileage", "quantity": "1.005", "expense_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(round.status, 201, "{}", round.json);
    assert_eq!(round.json["expense"]["unit"], "night");
    assert_eq!(round.json["expense"]["amount"], json!(2.51));
}

#[tokio::test]
async fn an_issued_invoice_locks_its_expense() {
    let app = app().await;
    seed_project(&app).await;
    let ann = app.member().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let id = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    let path = format!("{BASE}/{id}");
    let admin_id = admin.user_id;
    let sent = seed_invoice(&app, admin_id, "INV-1", "sent").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE expenses SET invoice_id = ?1, invoiced = 1 WHERE id = ?2",
            twb_core::rusqlite::params![sent, id],
        )?;
        Ok(())
    })
    .await;

    // Amount, tax, date, project, billable and currency cannot change.
    for change in [
        json!({"amount": "99"}),
        json!({"tax_amount": "0"}),
        json!({"expense_date": "2026-04-01"}),
        json!({"project_id": 1}),
        json!({"billable": false}),
        json!({"currency_code": "USD"}),
    ] {
        let reply = ann.patch(&path, change.clone()).await;
        assert_eq!(reply.status, 409, "{change}: {}", reply.json);
        assert_eq!(reply.json["code"], "expense_invoiced");
        assert!(reply.json["error"].as_str().unwrap().contains("INV-1"));
        assert_eq!(
            admin.patch(&path, change).await.status,
            409,
            "not even an admin"
        );
    }
    // Other fields can change.
    let ok = ann
        .patch(
            &path,
            json!({"title": "Taxi (edited)", "description": "new"}),
        )
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    // It cannot be rejected or deleted.
    assert_eq!(
        manager
            .post(&format!("{path}/approve"), json!({}))
            .await
            .status,
        200
    );
    assert_eq!(
        admin
            .post(&format!("{path}/delete"), json!({}))
            .await
            .status,
        409
    );
    assert_eq!(ann.delete(&path).await.status, 409);
    assert_eq!(
        manager
            .post(&format!("{path}/reject"), json!({"reason": "no"}))
            .await
            .status,
        400 // no longer pending
    );
    // A pending locked expense is refused on reject too.
    let pending = new_expense(&ann, base_expense()).await["id"]
        .as_i64()
        .unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE expenses SET invoice_id = ?1, invoiced = 1 WHERE id = ?2",
            twb_core::rusqlite::params![sent, pending],
        )?;
        Ok(())
    })
    .await;
    let reply = manager
        .post(&format!("{BASE}/{pending}/reject"), json!({"reason": "no"}))
        .await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert_eq!(reply.json["code"], "expense_invoiced");
    let bulk = admin
        .post(
            &format!("{BASE}/bulk-status"),
            json!({"expense_ids": [pending], "status": "rejected"}),
        )
        .await;
    assert_eq!(bulk.json["updated_count"], 0);
    assert_eq!(bulk.json["skipped_count"], 1);

    // A draft invoice or a cancelled one does not lock.
    app.write(move |tx| {
        tx.execute("UPDATE invoices SET status = 'draft' WHERE id = ?1", [sent])?;
        Ok(())
    })
    .await;
    assert_eq!(
        admin.patch(&path, json!({"amount": "60"})).await.status,
        200
    );
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'cancelled' WHERE id = ?1",
            [sent],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        admin.patch(&path, json!({"amount": "70"})).await.status,
        200
    );
    assert_eq!(
        admin
            .post(&format!("{path}/delete"), json!({}))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn expense_categories_carry_budgets_and_utilization() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let manager = app.manager().await;

    // A member cannot manage categories.
    assert_eq!(ann.post(CATS, json!({"name": "Meals"})).await.status, 403);
    assert_eq!(
        manager.post(CATS, json!({"name": "Meals"})).await.status,
        403
    );
    assert_eq!(
        ann.get(CATS).await.status,
        200,
        "anybody signed in may look"
    );

    let created = admin
        .post(
            CATS,
            json!({
                "name": "  Meals  ",
                "description": "  lunches  ",
                "code": "MEALS",
                "color": "#22c55e",
                "icon": "fa-utensils",
                "monthly_budget": "100",
                "quarterly_budget": "300",
                "yearly_budget": "1200",
                "budget_threshold_percent": 80,
                "requires_receipt": true,
                "requires_approval": true,
                "default_tax_rate": "8,5",
                "is_active": true,
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert_eq!(
        created.json["message"],
        "Expense category created successfully"
    );
    let category = &created.json["expense_category"];
    let cat_id = category["id"].as_i64().unwrap();
    assert_eq!(category["name"], "Meals");
    assert_eq!(category["description"], "lunches");
    assert_eq!(category["code"], "MEALS");
    assert_eq!(category["monthly_budget"], json!(100));
    assert_eq!(category["default_tax_rate"], json!(8.5));
    assert_eq!(category["is_active"], true);

    // A second category with the same name or code is refused.
    assert_eq!(admin.post(CATS, json!({"name": "meals"})).await.status, 409);
    assert_eq!(
        admin
            .post(CATS, json!({"name": "Other", "code": "meals"}))
            .await
            .status,
        409
    );
    // Wrong input.
    for body in [
        json!({}),
        json!({"name": "  "}),
        json!({"name": "X", "budget_threshold_percent": 101}),
        json!({"name": "X", "monthly_budget": "abc"}),
        json!({"name": "X", "default_tax_rate": "150"}),
        json!({"name": "X", "requires_receipt": "maybe"}),
    ] {
        let reply = admin.post(CATS, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
    }
    // An inactive category is hidden unless asked for.
    let _food = admin
        .post(CATS, json!({"name": "Food", "is_active": false}))
        .await
        .json["expense_category"]["id"]
        .as_i64()
        .unwrap();
    let active = admin.get(CATS).await;
    assert_eq!(active.json["count"], 1);
    let all = admin.get(&format!("{CATS}?include_inactive=true")).await;
    assert_eq!(all.json["count"], 2);
    assert_eq!(all.json["expense_categories"][0]["name"], "Food");
    let one = admin.get(&format!("{CATS}/{cat_id}")).await;
    assert_eq!(one.json["name"], "Meals");
    assert_eq!(one.json["monthly_utilization"]["spent"], json!(0));
    assert_eq!(one.json["monthly_utilization"]["budget_amount"], json!(100));

    // Update: name, budgets and a cleared description.
    let reply = admin
        .patch(
            &format!("{CATS}/{cat_id}"),
            json!({"description": null, "monthly_budget": "100"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["expense_category"]["description"], Value::Null);
    assert_eq!(
        admin
            .patch(&format!("{CATS}/{cat_id}"), json!({"name": "Food"}))
            .await
            .status,
        409
    );

    // Spending counts only approved and reimbursed expenses, matching by name or code.
    let first = new_expense(
        &ann,
        json!({"title": "Lunch", "category": "meals", "amount": "60", "expense_date": "2026-03-02"}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    new_expense(
        &ann,
        json!({"title": "Pending lunch", "category": "meals", "amount": "50", "expense_date": "2026-03-02"}),
    )
    .await;
    admin
        .post(&format!("{BASE}/{first}/approve"), json!({}))
        .await;
    let check = admin.get(&format!("{CATS}/{cat_id}")).await;
    let util = &check.json["monthly_utilization"];
    assert_eq!(util["spent"], json!(60));
    assert_eq!(util["budget_amount"], json!(100));
    assert_eq!(util["utilization_percent"], json!(60));
    assert_eq!(util["remaining_amount"], json!(40));
    assert_eq!(util["over_threshold"], false);

    // Another approved expense of 30 pushes it over the threshold.
    let second = new_expense(
        &ann,
        json!({"title": "Dinner", "category": "meals", "amount": "30", "expense_date": "2026-03-03"}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    admin
        .post(&format!("{BASE}/{second}/approve"), json!({}))
        .await;
    let alerts = admin.get(&format!("{CATS}/budget-alerts")).await;
    assert_eq!(alerts.status, 200, "{}", alerts.json);
    assert_eq!(alerts.json["period"], "monthly");
    assert_eq!(alerts.json["count"], 1);
    assert_eq!(alerts.json["alerts"][0]["category"]["id"], cat_id);
    assert_eq!(
        alerts.json["alerts"][0]["utilization"]["utilization_percent"],
        json!(90)
    );
    assert_eq!(
        alerts.json["alerts"][0]["utilization"]["over_threshold"],
        true
    );
    assert_eq!(
        admin
            .get(&format!("{CATS}/budget-alerts?period=quarterly"))
            .await
            .json["count"],
        0
    );
    // A member cannot ask for the alerts.
    assert_eq!(ann.get(&format!("{CATS}/budget-alerts")).await.status, 403);

    // Deactivate through the delete action: the row stays, inactive.
    let reply = admin
        .post(&format!("{CATS}/{cat_id}/delete"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json["message"],
        "Expense category deactivated successfully"
    );
    assert_eq!(reply.json["expense_category"]["is_active"], false);
    assert_eq!(admin.get(CATS).await.json["count"], 0);
    assert_eq!(
        admin.get(&format!("{CATS}?include_inactive=1")).await.json["count"],
        2
    );
    assert_eq!(admin.get(&format!("{CATS}/999")).await.status, 404);
}

#[tokio::test]
async fn the_expense_report_and_dashboard_count_the_rows() {
    let app = app().await;
    seed_project(&app).await;
    let ann = app.member().await;
    let admin = app.admin().await;
    let manager = app.manager().await;

    let make = |body: Value| {
        let ann = ann.clone();
        async move { new_expense(&ann, body).await["id"].as_i64().unwrap() }
    };
    let _e1 = make(json!({"title": "Meals 1", "category": "meals", "amount": "10", "expense_date": "2026-03-01"})).await;
    let e2 = make(json!({"title": "Meals 2", "category": "meals", "amount": "20", "tax_amount": "2", "expense_date": "2026-03-02", "project_id": 1})).await;
    let e3 = make(json!({"title": "Travel 1", "category": "travel", "amount": "5", "expense_date": "2026-03-03"})).await;
    let e4 = make(json!({"title": "Travel 2", "category": "travel", "amount": "15", "expense_date": "2026-03-04", "reimbursable": false})).await;
    make(
        json!({"title": "Old", "category": "travel", "amount": "99", "expense_date": "2026-02-20"}),
    )
    .await;
    admin.post(&format!("{BASE}/{e2}/approve"), json!({})).await;
    admin.post(&format!("{BASE}/{e4}/approve"), json!({})).await;
    admin
        .post(&format!("{BASE}/{e3}/reject"), json!({"reason": "no"}))
        .await;

    // Default range: this month in the office (clock 2026-03-04 UTC).
    let dash = admin.get(&format!("{BASE}/dashboard")).await;
    assert_eq!(dash.status, 200, "{}", dash.json);
    assert_eq!(dash.json["start_date"], "2026-03-01");
    assert_eq!(dash.json["end_date"], "2026-03-04");
    assert_eq!(dash.json["total_expenses"], 4);
    assert_eq!(dash.json["total_amount"], json!(52));
    assert_eq!(dash.json["pending_count"], 1);
    assert_eq!(dash.json["approved_count"], 2);
    assert_eq!(dash.json["rejected_count"], 1);
    assert_eq!(dash.json["reimbursed_count"], 0);
    assert_eq!(dash.json["pending_reimbursement"], 1);
    assert_eq!(
        dash.json["category_stats"],
        json!([
            {"category": "meals", "total_amount": 32, "count": 2},
            {"category": "travel", "total_amount": 20, "count": 2},
        ])
    );
    assert_eq!(dash.json["recent_expenses"][0]["id"], e4);
    assert_eq!(dash.json["recent_expenses"].as_array().unwrap().len(), 4);
    // With the date range given, the old expense counts too.
    let feb = admin
        .get(&format!(
            "{BASE}/dashboard?start_date=2026-02-01&end_date=2026-03-31"
        ))
        .await;
    assert_eq!(feb.json["total_expenses"], 5);
    assert_eq!(feb.json["total_amount"], json!(151));
    // A member sees only the own expenses, with their own money.
    let own = ann.get(&format!("{BASE}/dashboard")).await;
    assert_eq!(own.json["total_amount"], json!(52), "own rows");
    let manager_dash = manager.get(&format!("{BASE}/dashboard")).await;
    assert_eq!(manager_dash.json["total_expenses"], 0);
    assert_eq!(
        admin
            .get(&format!("{BASE}/dashboard?start_date=bad"))
            .await
            .status,
        400
    );

    // The report: administrator only, dates required.
    let report = admin
        .get("/api/v1/reports/expenses?start_date=2026-03-01&end_date=2026-03-31")
        .await;
    assert_eq!(report.status, 200, "{}", report.json);
    assert_eq!(report.json["total_amount"], json!(52));
    assert_eq!(report.json["count"], 4);
    assert_eq!(report.json["filters"]["start_date"], "2026-03-01");
    assert_eq!(report.json["filters"]["end_date"], "2026-03-31");
    assert_eq!(
        report.json["by_category"],
        json!([
            {"category": "meals", "total_amount": 32, "count": 2},
            {"category": "travel", "total_amount": 20, "count": 2},
        ])
    );
    assert_eq!(
        report.json["by_project"],
        json!([
            {"project_id": null, "total_amount": 30, "count": 3},
            {"project_id": 1, "total_amount": 22, "count": 1},
        ])
    );
    assert_eq!(
        report.json["by_user"],
        json!([{"user_id": ann.user_id, "total_amount": 52, "count": 4}])
    );
    let filtered = admin
        .get("/api/v1/reports/expenses?start_date=2026-03-01&end_date=2026-03-31&category=meals&project_id=1&status=approved")
        .await;
    assert_eq!(filtered.json["total_amount"], json!(22));
    assert_eq!(filtered.json["count"], 1);
    let missing = admin.get("/api/v1/reports/expenses").await;
    assert_eq!(missing.status, 400);
    assert!(missing.json["fields"]["start_date"].is_string());
    assert!(missing.json["fields"]["end_date"].is_string());
    let reversed = admin
        .get("/api/v1/reports/expenses?start_date=2026-03-31&end_date=2026-03-01")
        .await;
    assert_eq!(reversed.status, 400);
    assert!(reversed.json["fields"]["end_date"].is_string());
    assert_eq!(
        manager
            .get("/api/v1/reports/expenses?start_date=2026-03-01&end_date=2026-03-31")
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn the_export_has_the_old_columns_and_the_own_rows_only() {
    let app = app().await;
    seed_project(&app).await;
    let (ann, bob) = (app.member().await, app.member().await);
    let admin = app.admin().await;
    new_expense(&ann, base_expense()).await;
    new_expense(
        &bob,
        json!({"title": "Bob's", "category": "other", "amount": "7", "expense_date": "2026-03-03"}),
    )
    .await;

    let csv = admin.get(&format!("{BASE}/export")).await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    let header = text.lines().next().unwrap().trim_start_matches('\u{feff}');
    assert_eq!(
        header,
        "Date,Title,Category,Amount,Tax,Total,Currency,Status,Vendor,Payment Method,Project,Client,User,Billable,Reimbursable,Invoiced,Receipt Number,Notes"
    );
    assert!(text.contains("2026-03-02,Taxi to the airport,travel,42.5,8.5,51,EUR,pending,City Taxi,credit_card,,,member1,Yes,Yes,No,,"));
    assert!(text.contains(",Yes,Yes,No,,"));
    assert!(text.contains("2026-03-03,Bob's,other,7,0,7,EUR,pending"));
    assert_eq!(text.lines().count(), 3);
    // A non-admin exports only the own rows.
    let own = ann.get(&format!("{BASE}/export")).await.text();
    assert!(own.contains("Taxi to the airport"));
    assert!(!own.contains("Bob's"));
    let bob_csv = bob.get(&format!("{BASE}/export")).await.text();
    assert!(bob_csv.contains("Bob's"));
    assert!(!bob_csv.contains("Taxi"));
    // Search and filters apply.
    let filtered = admin
        .get(&format!("{BASE}/export?category=travel&q=airport"))
        .await
        .text();
    assert_eq!(filtered.lines().count(), 2);
    let none = admin.get(&format!("{BASE}/export?q=zzz")).await.text();
    assert_eq!(none.lines().count(), 1);
}

#[tokio::test]
async fn a_receipt_is_stored_served_and_removed() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let admin = app.admin().await;
    let png: &[u8] = b"\x89PNG\r\n\x1a\nreceipt bytes";
    let data = json!({
        "title": "Ride",
        "category": "travel",
        "amount": "12.50",
        "expense_date": "2026-03-02",
    })
    .to_string();
    let (kind, body) = multipart(
        &[("data", data.as_str())],
        Some(("receipt_file", "ticket.png", "image/png", png)),
    )
    .await;
    let reply = ann.send(Method::POST, BASE, &kind, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["expense"]["id"].as_i64().unwrap();
    let path = admin.get(&format!("{BASE}/{id}")).await.json["expense"]["receipt_path"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        path.starts_with("receipts/") && path.ends_with(".png"),
        "{path}"
    );

    // The owner and an administrator see the file; another person does not.
    let served = ann.get(&format!("{BASE}/{id}/receipt")).await;
    assert_eq!(served.status, 200);
    assert_eq!(served.body, png);
    assert_eq!(
        served
            .headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap(),
        "image/png"
    );
    assert_eq!(admin.get(&format!("{BASE}/{id}/receipt")).await.status, 200);
    assert_eq!(bob.get(&format!("{BASE}/{id}/receipt")).await.status, 404);

    // Wrong type or wrong content is refused, and no row is made.
    let (kind, body) = multipart(
        &[("data", data.as_str())],
        Some(("receipt_file", "notes.txt", "text/plain", b"hello")),
    )
    .await;
    let reply = ann.send(Method::POST, BASE, &kind, body).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert!(reply.json["fields"]["receipt_file"].is_string());
    let (kind, body) = multipart(
        &[("data", data.as_str())],
        Some(("receipt_file", "fake.png", "image/png", b"<html>")),
    )
    .await;
    let reply = ann.send(Method::POST, BASE, &kind, body).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(admin.get(BASE).await.json["total"], 1);

    // A new receipt on the edit replaces the old file.
    let second: &[u8] = b"\x89PNG\r\n\x1a\nnew receipt bytes";
    let (kind, body) = multipart(
        &[("data", json!({"title": "Ride 2"}).to_string().as_str())],
        Some(("receipt_file", "new.png", "image/png", second)),
    )
    .await;
    let reply = ann
        .send(Method::PATCH, &format!("{BASE}/{id}"), &kind, body)
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let new_path = admin.get(&format!("{BASE}/{id}")).await.json["expense"]["receipt_path"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(new_path, path);
    assert_eq!(
        ann.get(&format!("{BASE}/{id}/receipt")).await.body,
        second.to_vec()
    );
    assert!(
        app.app.files().path(&path).is_ok(),
        "the old path is a valid path"
    );
    // The old file is gone from the files folder.
    assert!(app.app.files().read(&path).await.is_err());

    // A hard delete removes the receipt too.
    ann.post(&format!("{BASE}/{id}/delete"), json!({})).await;
    assert!(app.app.files().read(&new_path).await.is_err());
    assert_eq!(admin.get(&format!("{BASE}/{id}/receipt")).await.status, 404);
}

#[tokio::test]
async fn a_receipt_is_scanned_and_suggested() {
    let app = app().await;
    let ann = app.member().await;
    let png: &[u8] = include_bytes!("data/receipt.png");
    let (kind, body) = multipart(
        &[("lang", "eng")],
        Some(("receipt_file", "receipt.png", "image/png", png)),
    )
    .await;
    let reply = ann
        .send(Method::POST, &format!("{BASE}/scan-receipt"), &kind, body)
        .await;
    if !twb_expenses::ocr::is_ocr_available() {
        assert_eq!(reply.status, 503, "{}", reply.json);
        assert_eq!(reply.json["code"], "ocr_unavailable");
        let text = reply.json["error"].as_str().unwrap_or_default();
        assert!(
            !text.contains("Tesseract") && !text.contains("pytesseract"),
            "the text for a non-technical person: {text}"
        );
        return;
    }
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["receipt_data"]["total"], json!(12.5));
    assert_eq!(reply.json["receipt_data"]["tax"], json!(2));
    assert_eq!(reply.json["suggestions"]["amount"], json!(12.5));
    assert_eq!(reply.json["suggestions"]["expense_date"], "2026-03-01");
    assert!(
        reply.json["suggestions"]["title"]
            .as_str()
            .unwrap()
            .contains("ACME")
    );

    // Without a good file or language the door refuses.
    let (kind, body) = multipart(
        &[("lang", "eng")],
        Some(("receipt_file", "notes.txt", "text/plain", b"hello")),
    )
    .await;
    assert_eq!(
        ann.send(Method::POST, &format!("{BASE}/scan-receipt"), &kind, body)
            .await
            .status,
        400
    );
    let (kind, body) = multipart(
        &[("lang", "none")],
        Some(("receipt_file", "receipt.png", "image/png", png)),
    )
    .await;
    let bad_lang = ann
        .send(Method::POST, &format!("{BASE}/scan-receipt"), &kind, body)
        .await;
    assert_eq!(bad_lang.status, 400);
    assert!(bad_lang.json["fields"]["lang"].is_string());
    let (kind, body) = multipart(&[("lang", "eng")], None).await;
    let no_file = ann
        .send(Method::POST, &format!("{BASE}/scan-receipt"), &kind, body)
        .await;
    assert_eq!(no_file.status, 400);
    assert!(no_file.json["fields"]["receipt_file"].is_string());
}

#[tokio::test]
async fn the_expense_doors_need_sign_in_key_scope_and_module() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    assert_eq!(app.anonymous().get(CATS).await.status, 401);

    let reader = app.api_key(&ann, &["read:expenses"]).await;
    assert_eq!(reader.get(BASE).await.status, 200);
    assert_eq!(reader.get(CATS).await.status, 200);
    assert_eq!(reader.post(BASE, base_expense()).await.status, 403);
    let other_scope = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(other_scope.get(BASE).await.status, 403);
    let writer = app.api_key(&ann, &["write:expenses"]).await;
    assert_eq!(writer.post(BASE, base_expense()).await.status, 201);

    // A change without the X-TWB header is refused.
    assert_eq!(
        ann.clone()
            .without_header("x-twb")
            .post(BASE, base_expense())
            .await
            .status,
        403
    );

    // The expenses module switches the doors off.
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["expenses"]"#))
        .await;
    let off = ann.get(BASE).await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
    let off_cat = app.admin().await.get(CATS).await;
    assert_eq!(off_cat.status, 403);
    app.write(|tx| tx.set_setting("disabled_module_ids", "[]"))
        .await;

    // The person setting and its page.
    let page = "/api/v1/settings/expenses";
    assert_eq!(ann.get(page).await.json, json!({"ui_show_expenses": true}));
    assert_eq!(
        ann.put(page, json!({"ui_show_expenses": false})).await.json,
        json!({"ui_show_expenses": false})
    );
    assert_eq!(
        app.admin().await.get(page).await.json,
        json!({"ui_show_expenses": true})
    );

    // Choices and pending count.
    seed_project(&app).await;
    let choices = ann.get(&format!("{BASE}/choices")).await;
    assert_eq!(choices.status, 200, "{}", choices.json);
    assert!(
        choices.json["categories"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "travel")
    );
    assert_eq!(choices.json["payment_methods"].as_array().unwrap().len(), 7);
    assert_eq!(choices.json["projects"][0]["name"], "Lease");
    assert_eq!(choices.json["clients"][0]["name"], "Acme");
    assert!(choices.json["users"].as_array().unwrap().is_empty());
    let admin_choices = app.admin().await.get(&format!("{BASE}/choices")).await;
    assert!(!admin_choices.json["users"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn expense_events_go_only_to_the_owner_and_those_who_see_all() {
    let app = app().await;
    let ann = app.member().await;
    let made = new_expense(&ann, base_expense()).await;
    let id = made["id"].as_i64().unwrap();
    let text: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT audience FROM core_events WHERE name = 'expense.created' AND json_extract(payload, '$.id') = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    let audience: Value = serde_json::from_str(&text).expect("an audience");
    assert_eq!(audience["user_id"], json!(ann.user_id), "{audience}");
    assert_eq!(audience["or_permission"], "view_all_time_entries");
}

async fn limited_admin(app: &TestApp) -> Client {
    let (id, token) = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO users (username, email, role, created_at)
                 VALUES ('editedadmin', 'edited@example.test', 'admin', ?1)",
                [now],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT OR IGNORE INTO roles (name, created_at, updated_at) VALUES ('limitedadmin', ?1, ?1)",
                [now],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at)
                 SELECT r.id, p.id, ?1 FROM roles r, permissions p
                 WHERE r.name = 'limitedadmin' AND p.name = 'view_own_projects'",
                [now],
            )?;
            tx.execute(
                "INSERT INTO user_roles (user_id, role_id, assigned_at)
                 SELECT ?1, id, ?2 FROM roles WHERE name = 'limitedadmin'",
                (id, now),
            )?;
            let token = twb_core::auth::create_session(tx, id, true)?;
            Ok((id, token))
        })
        .await;
    let mut client = app
        .anonymous()
        .with_header(
            "cookie",
            format!("{}={token}", twb_core::auth::SESSION_COOKIE),
        )
        .with_header("x-twb", "1");
    client.user_id = id;
    client.username = "editedadmin".to_owned();
    client
}

#[tokio::test]
async fn a_unit_price_is_shown_to_people_who_enter_expenses_and_the_amount_rounds_once() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let made = admin
        .post(
            CATS,
            json!({"name": "Night", "code": "night", "unit": "night", "unit_price": "0.6633"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let cat_id = made.json["expense_category"]["id"].as_i64().unwrap();

    // A person who may enter expenses sees the unit price of the category.
    let cats = ann.get(CATS).await;
    assert_eq!(cats.status, 200, "{}", cats.json);
    let row = cats.json["expense_categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Night")
        .unwrap()
        .clone();
    assert_eq!(row["unit_price"], json!(0.6633));
    assert!(row["monthly_budget"].is_null());
    let one = ann.get(&format!("{CATS}/{cat_id}")).await;
    assert_eq!(one.json["unit_price"], json!(0.6633));

    // 1.5 x 0.6633 = 0.99495: rounded once to cents it is 0.99 (not 1.00).
    let first = ann
        .post(
            BASE,
            json!({
                "title": "Night at the hotel",
                "category": "night",
                "quantity": "1.5",
                "amount": "999",
                "expense_date": "2026-03-02",
            }),
        )
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    assert_eq!(first.json["expense"]["amount"], json!(0.99));
    assert_eq!(first.json["expense"]["unit_price"], json!(0.6633));
    assert_eq!(first.json["expense"]["unit"], "night");

    // An old expense entered as an amount stays editable after its category gets a unit price.
    let old = ann
        .post(
            BASE,
            json!({
                "title": "Old trip",
                "category": "travel",
                "amount": "10",
                "expense_date": "2026-03-02",
            }),
        )
        .await;
    assert_eq!(old.status, 201, "{}", old.json);
    let old_id = old.json["expense"]["id"].as_i64().unwrap();
    let changed = admin
        .post(
            CATS,
            json!({"name": "travel", "unit": "day", "unit_price": "2.5"}),
        )
        .await;
    assert_eq!(changed.status, 201, "{}", changed.json);
    let kept = ann
        .put(&format!("{BASE}/{old_id}"), json!({"notes": "kept"}))
        .await;
    assert_eq!(kept.status, 200, "{}", kept.json);
    assert_eq!(kept.json["expense"]["amount"], json!(10));
    assert!(kept.json["expense"]["quantity"].is_null());
    let new_amount = ann
        .put(&format!("{BASE}/{old_id}"), json!({"amount": "12.5"}))
        .await;
    assert_eq!(new_amount.status, 200, "{}", new_amount.json);
    assert_eq!(new_amount.json["expense"]["amount"], json!(12.5));
    let empty = ann
        .put(
            &format!("{BASE}/{old_id}"),
            json!({"notes": "still", "quantity": ""}),
        )
        .await;
    assert_eq!(empty.status, 200, "{}", empty.json);
    assert_eq!(empty.json["expense"]["amount"], json!(12.5));
    // A quantity that the person now types changes the amount.
    let with_qty = ann
        .put(&format!("{BASE}/{old_id}"), json!({"quantity": "3"}))
        .await;
    assert_eq!(with_qty.status, 200, "{}", with_qty.json);
    assert_eq!(with_qty.json["expense"]["amount"], json!(7.5));
    assert_eq!(with_qty.json["expense"]["quantity"], json!(3));
    // A new expense of that category needs its quantity.
    let missing = ann
        .post(
            BASE,
            json!({
                "title": "New trip",
                "category": "travel",
                "amount": "10",
                "expense_date": "2026-03-02",
            }),
        )
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert!(missing.json["fields"]["quantity"].is_string());
}

#[tokio::test]
async fn an_edited_admin_without_see_prices_cannot_read_or_change_another_persons_money() {
    let app = app().await;
    let ann = app.member().await;
    let manager = app.manager().await;
    let edited = limited_admin(&app).await;
    let id = new_expense(
        &ann,
        json!({"title": "Hotel", "category": "accommodation", "amount": "100", "expense_date": "2026-03-02"}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let path = format!("{BASE}/{id}");
    manager.post(&format!("{path}/approve"), json!({})).await;

    // The edited admin has no see_prices, so the row and its money are not visible.
    assert_eq!(edited.get(&path).await.status, 404);
    assert_eq!(edited.put(&path, json!({})).await.status, 404);
    assert_eq!(
        edited.patch(&path, json!({"notes": "mine"})).await.status,
        404
    );
    assert_eq!(
        edited
            .post(&format!("{path}/reimburse"), json!({}))
            .await
            .status,
        404
    );
    let after = app.read(move |r| twb_expenses::store::get(r, id)).await;
    assert_eq!(after.status, twb_expenses::rules::Status::Approved);
    assert_eq!(after.notes, None);
    assert!(!after.reimbursed);

    // A pending row of another person is not visible to this edited admin either.
    let pending = new_expense(
        &ann,
        json!({"title": "Taxi", "category": "travel", "amount": "10", "expense_date": "2026-03-02"}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        edited
            .put(&format!("{BASE}/{pending}"), json!({"notes": "mine"}))
            .await
            .status,
        404
    );

    // The person's own row stays visible and editable.
    let mine = new_expense(
        &edited,
        json!({"title": "My own", "category": "travel", "amount": "5", "expense_date": "2026-03-02"}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let own = edited
        .put(&format!("{BASE}/{mine}"), json!({"notes": "mine"}))
        .await;
    assert_eq!(own.status, 200, "{}", own.json);
    assert_eq!(own.json["expense"]["amount"], json!(5));
}
