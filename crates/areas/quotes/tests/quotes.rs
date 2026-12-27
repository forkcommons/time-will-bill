use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/quotes";

async fn app() -> (TestApp, i64) {
    let app = TestApp::new(vec![
        twb_quotes::area(),
        twb_projects::area(),
        twb_stock::area(),
        twb_settings::area(),
    ])
    .await;
    let client = make_client(&app, "Example Client").await;
    (app, client)
}

async fn make_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, created_at, updated_at) VALUES (?1, 'client@example.test', ?2, ?2)",
            params![name, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

fn simple_quote(client: i64, title: &str) -> Value {
    json!({
        "client_id": client,
        "title": title,
        "items": [{"description": "Design", "quantity": 1, "unit_price": 100}]
    })
}

async fn new_quote(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["quote"].clone()
}

fn multipart(
    fields: &[(&str, &str)],
    file_field: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> (String, Vec<u8>) {
    let boundary = "----twbquotestest";
    let mut body: Vec<u8> = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

async fn set_valid_until(app: &TestApp, id: i64, day: &'static str) {
    app.write(move |tx| {
        tx.execute(
            "UPDATE quotes SET valid_until = ?1 WHERE id = ?2",
            params![day, id],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn a_quote_is_made_read_changed_and_deleted() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let body = json!({
        "client_id": client,
        "title": "Website rebuild",
        "description": "  The work  ",
        "tax_rate": 20,
        "discount_type": "percentage",
        "discount_amount": 10,
        "discount_reason": "Spring",
        "coupon_code": "save10",
        "payment_terms": "Net 30",
        "valid_until": "2026-03-31",
        "items": [
            {"description": "Design", "quantity": 2, "unit_price": 500, "unit": "hours"},
            {"line_kind": "expense", "display_name": "Hotel", "description": "Three nights", "category": "travel", "line_date": "2026-03-03", "unit_price": 150},
            {"line_kind": "good", "display_name": "Cable", "description": "HDMI", "category": "product", "quantity": 3, "unit_price": 50, "sku": "SKU-9"},
            {"description": "  "}
        ]
    });
    let quote = new_quote(&admin, body).await;
    assert_eq!(quote["quote_number"], "QUO-20260304-001");
    assert_eq!(quote["status"], "draft");
    assert_eq!(quote["description"], "The work");
    assert_eq!(quote["coupon_code"], "SAVE10");
    assert_eq!(quote["client_name"], "Example Client");
    assert_eq!(quote["subtotal"], json!(1300));
    assert_eq!(quote["discount_value"], json!(130));
    assert_eq!(quote["subtotal_after_discount"], json!(1170));
    assert_eq!(quote["tax_amount"], json!(234));
    assert_eq!(quote["total_amount"], json!(1404));
    assert_eq!(quote["is_draft"], true);
    let items = quote["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["line_kind"], "item");
    assert_eq!(items[0]["display_name"], Value::Null);
    assert_eq!(items[1]["line_kind"], "expense");
    assert_eq!(items[1]["display_name"], "Hotel");
    assert_eq!(items[1]["category"], "travel");
    assert_eq!(items[1]["line_date"], "2026-03-03");
    assert_eq!(items[2]["line_kind"], "good");
    assert_eq!(items[2]["sku"], "SKU-9");
    assert_eq!(items[2]["total_amount"], json!(150));
    let id = quote["id"].as_i64().unwrap();

    // The list has the old keys and the analytics of the old panel.
    let list = admin.get("/api/v1/quotes?analytics=true").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["quotes"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["pagination"]["pages"], 1);
    let analytics = &list.json["analytics"];
    assert_eq!(analytics["total_quotes"], 1);
    assert_eq!(analytics["quotes_by_status"]["draft"], 1);
    assert_eq!(analytics["total_value"], json!(1404));
    assert_eq!(analytics["avg_value"], json!(1404));
    assert_eq!(analytics["quotes_by_client"][0]["name"], "Example Client");
    assert_eq!(analytics["quotes_by_client"][0]["total"], json!(1404));
    assert_eq!(list.json["analytics"]["recent_quotes"], 1);

    // Search and status filter.
    let found = admin.get("/api/v1/quotes?q=rebuild").await;
    assert_eq!(found.json["total"], 1);
    let none = admin.get("/api/v1/quotes?q=nothing").await;
    assert_eq!(none.json["total"], 0);
    let sent_only = admin.get("/api/v1/quotes?status=sent").await;
    assert_eq!(sent_only.json["total"], 0);

    // Update: keep one old line, clear the discount.
    let first_item = items[0]["id"].as_i64().unwrap();
    let reply = admin
        .put(
            &format!("{BASE}/{id}"),
            json!({
                "title": "Website rebuild v2",
                "discount_type": null,
                "discount_amount": null,
                "items": [{"id": first_item, "description": "Design v2", "quantity": 1, "unit_price": 800}]
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let quote = &reply.json["quote"];
    assert_eq!(quote["title"], "Website rebuild v2");
    assert_eq!(quote["items"].as_array().unwrap().len(), 1);
    assert_eq!(quote["items"][0]["id"], first_item);
    assert_eq!(quote["subtotal"], json!(800));
    assert_eq!(quote["discount_value"], json!(0));
    assert_eq!(quote["tax_amount"], json!(160));
    assert_eq!(quote["total_amount"], json!(960));

    // The detail carries attachments, images and versions.
    let detail = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(detail.status, 200);
    assert_eq!(detail.json["quote"]["id"], id);
    assert!(detail.json["attachments"].is_array());
    assert!(detail.json["images"].is_array());
    assert!(detail.json["versions"].is_array());

    // Deleting it removes it.
    assert_eq!(admin.delete(&format!("{BASE}/{id}")).await.status, 200);
    assert_eq!(admin.get(&format!("{BASE}/{id}")).await.status, 404);

    let (actions, events): (Vec<String>, Vec<String>) = {
        let uid = admin.user_id;
        let events = app
            .events()
            .await
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        let actions = app
            .read(move |r| {
                let mut q = r.prepare(
                    "SELECT action FROM audit_logs WHERE entity_type = 'quote' AND user_id = ?1 ORDER BY id",
                )?;
                let actions = q
                    .query_map([uid], |x| x.get(0))?
                    .collect::<twb_core::rusqlite::Result<Vec<String>>>()?;
                Ok(actions)
            })
            .await;
        (actions, events)
    };
    assert_eq!(actions, ["created", "updated", "deleted"]);
    assert!(events.contains(&"quote.created".to_owned()));
    assert!(events.contains(&"quote.updated".to_owned()));
    assert!(events.contains(&"quote.deleted".to_owned()));
}

#[tokio::test]
async fn totals_round_half_up_and_a_discount_cannot_go_past_the_subtotal() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Rounding",
            "tax_rate": 10,
            "items": [{"description": "Small", "quantity": 1, "unit_price": "2.675"}]
        }),
    )
    .await;
    assert_eq!(quote["subtotal"], json!(2.68));
    assert_eq!(quote["tax_amount"], json!(0.27));
    assert_eq!(quote["total_amount"], json!(2.95));

    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Big discount",
            "discount_type": "fixed",
            "discount_amount": 250,
            "items": [{"description": "Small", "quantity": 1, "unit_price": 100}]
        }),
    )
    .await;
    assert_eq!(quote["discount_value"], json!(100));
    assert_eq!(quote["total_amount"], json!(0));
}

#[tokio::test]
async fn the_list_hides_prices_and_scopes_rows_to_their_owner() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(&admin, simple_quote(client, "Admin quote")).await;
    let id = quote["id"].as_i64().unwrap();

    // A member (own rows only, no see_prices) sees nothing of the admin's quote.
    let member = app.member().await;
    assert_eq!(member.get(&format!("{BASE}/{id}")).await.status, 404);
    assert_eq!(member.get(BASE).await.json["total"], 0);
    assert_eq!(
        member
            .put(&format!("{BASE}/{id}"), json!({"title": "x"}))
            .await
            .status,
        404
    );
    assert_eq!(member.delete(&format!("{BASE}/{id}")).await.status, 404);
    // A member cannot create a quote with a cookie (no create_quotes).
    assert_eq!(
        member.post(BASE, simple_quote(client, "No")).await.status,
        403
    );

    // With create_quotes (but no edit_quotes) they own their quote, without prices.
    let maker = app
        .with_permissions(&["create_quotes", "view_clients"])
        .await;
    let own = new_quote(&maker, simple_quote(client, "My quote")).await;
    let own_id = own["id"].as_i64().unwrap();
    let list = maker.get("/api/v1/quotes?analytics=true").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    let row = &list.json["items"][0];
    assert_eq!(row["id"], own_id);
    assert_eq!(row["total_amount"], Value::Null);
    assert_eq!(row["subtotal"], Value::Null);
    assert_eq!(row["discount_value"], Value::Null);
    assert_eq!(row["items"][0]["unit_price"], Value::Null);
    assert_eq!(row["items"][0]["total_amount"], Value::Null);
    let analytics = &list.json["analytics"];
    assert_eq!(analytics["total_value"], Value::Null);
    assert_eq!(analytics["accepted_value"], Value::Null);
    assert_eq!(analytics["avg_value"], Value::Null);
    assert_eq!(analytics["quotes_by_client"][0]["total"], Value::Null);
    // The hidden number cannot be found through a sort or a search.
    assert_eq!(
        maker.get("/api/v1/quotes?sort=total_amount").await.status,
        400
    );
    assert_eq!(maker.get("/api/v1/quotes?q=Admin").await.json["total"], 0);

    // A manager with see_prices still only sees own quotes (no edit_quotes).
    let manager = app.manager().await;
    assert_eq!(manager.get(&format!("{BASE}/{id}")).await.status, 404);
    assert_eq!(manager.get(BASE).await.json["total"], 0);
    let seen = admin.get(BASE).await;
    assert_eq!(seen.json["total"], 2);
    // Admins see prices.
    assert!(seen.json["items"][0]["total_amount"].is_number());

    // API keys: only with the right scope.
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    let reader = app.api_key(&admin, &["read:quotes"]).await;
    assert_eq!(reader.get(BASE).await.status, 200);
    let wrong = app.api_key(&admin, &["read:projects"]).await;
    assert_eq!(wrong.get(BASE).await.status, 403);
    let writer = app.api_key(&maker, &["write:quotes"]).await;
    let made = writer.post(BASE, simple_quote(client, "By key")).await;
    assert_eq!(made.status, 201, "{}", made.json);
    let made_id = made.json["quote"]["id"].as_i64().unwrap();
    assert_eq!(
        writer.delete(&format!("{BASE}/{made_id}")).await.status,
        200
    );
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let bad_bodies = [
        json!({}),
        json!({"client_id": client}),
        json!({"title": "No client"}),
        json!({"client_id": 999_999, "title": "Unknown client"}),
        json!({"client_id": client, "title": "x", "tax_rate": 150}),
        json!({"client_id": client, "title": "x", "discount_type": "percentage", "discount_amount": 150}),
        json!({"client_id": client, "title": "x", "discount_type": "fixed", "discount_amount": -5}),
        json!({"client_id": client, "title": "x", "currency_code": "ZZZ"}),
        json!({"client_id": client, "title": "x", "valid_until": "tomorrow"}),
        json!({"client_id": client, "title": "x", "items": [{"description": "a", "quantity": "lots", "unit_price": 1}]}),
    ];
    for body in bad_bodies {
        let reply = admin.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
    }
    let quote = new_quote(&admin, simple_quote(client, "Good")).await;
    let id = quote["id"].as_i64().unwrap();
    assert_eq!(
        admin
            .put(&format!("{BASE}/{id}"), json!({"tax_rate": 101}))
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .put(&format!("{BASE}/{id}"), json!({"title": "  "}))
            .await
            .status,
        400
    );
    assert_eq!(admin.get("/api/v1/quotes?status=done").await.status, 400);
    assert_eq!(admin.get("/api/v1/quotes/x").await.status, 404);
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/accept"), json!({}))
            .await
            .status,
        409
    );
}

#[tokio::test]
async fn a_draft_quote_goes_through_approval_before_it_can_be_sent() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Needs a yes",
            "requires_approval": true,
            "items": [{"description": "Work", "quantity": 1, "unit_price": 100}]
        }),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    assert_eq!(quote["approval_status"], "not_required");
    assert_eq!(quote["can_be_sent"], false);

    let reply = admin.post(&format!("{BASE}/{id}/send"), json!({})).await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert!(reply.json["error"].as_str().unwrap().contains("approved"));

    let reply = admin
        .post(&format!("{BASE}/{id}/request-approval"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["quote"]["approval_status"], "pending");

    // Only approve_quotes may approve.
    let editor = app
        .with_permissions(&["edit_quotes", "see_prices", "view_clients"])
        .await;
    assert_eq!(
        editor
            .post(&format!("{BASE}/{id}/approve"), json!({}))
            .await
            .status,
        403
    );

    let reply = admin
        .post(
            &format!("{BASE}/{id}/approve"),
            json!({"notes": "Looks good"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let quote = &reply.json["quote"];
    assert_eq!(quote["approval_status"], "approved");
    assert_eq!(quote["approved_by"], admin.user_id);
    assert!(
        quote["notes"]
            .as_str()
            .unwrap()
            .ends_with("Approval notes: Looks good")
    );

    // A material edit resets the approval to pending.
    let reply = admin
        .post(
            &format!("{BASE}/{id}/edit"),
            json!({"title": "Needs a yes (changed)", "items": [{"description": "More work", "quantity": 1, "unit_price": 200}]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["quote"]["approval_status"], "pending");
    assert_eq!(reply.json["quote"]["approved_by"], Value::Null);

    // A reason is required to reject.
    let reply = admin
        .post(&format!("{BASE}/{id}/reject-approval"), json!({}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["fields"]["reason"],
        "Rejection reason is required"
    );
    let reply = admin
        .post(
            &format!("{BASE}/{id}/reject-approval"),
            json!({"reason": "Too cheap"}),
        )
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["quote"]["approval_status"], "rejected");
    assert_eq!(reply.json["quote"]["rejection_reason"], "Too cheap");
    assert_eq!(reply.json["quote"]["rejected_by"], admin.user_id);

    // Ask again, approve, send.
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/request-approval"), json!({}))
            .await
            .json["quote"]["approval_status"],
        "pending"
    );
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/approve"), json!({}))
            .await
            .json["quote"]["approval_status"],
        "approved"
    );
    let before = app.mails().await.len();
    let reply = admin.post(&format!("{BASE}/{id}/send"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["quote"]["status"], "sent");
    assert!(reply.json["quote"]["sent_at"].is_string());
    let mails = app.mails().await.split_off(before);
    assert!(mails.iter().any(|m| m.subject.contains("has been sent")));

    // A sent quote cannot be edited or deleted through the screen doors.
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/edit"), json!({"title": "Late edit"}))
            .await
            .status,
        409
    );
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/delete"), json!({}))
            .await
            .status,
        409
    );

    let names: Vec<String> = app
        .events()
        .await
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    for wanted in [
        "quote.approval.requested",
        "quote.approved",
        "quote.approval.rejected",
        "quote.sent",
    ] {
        assert!(names.contains(&wanted.to_owned()), "missing {wanted}");
    }
}

#[tokio::test]
async fn accepting_a_quote_creates_a_project_with_its_amount() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Fixed price work",
            "tax_rate": 10,
            "items": [{"description": "Work", "quantity": 1, "unit_price": 100}]
        }),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/accept"), json!({}))
            .await
            .status,
        409
    );
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/send"), json!({}))
            .await
            .status,
        200
    );
    let before = app.mails().await.len();
    let reply = admin
        .post(
            &format!("{BASE}/{id}/accept"),
            json!({"project_name": "Fixed price project"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let project_id = reply.json["project_id"].as_i64().unwrap();
    let quote = &reply.json["quote"];
    assert_eq!(quote["status"], "accepted");
    assert_eq!(quote["accepted_by"], admin.user_id);
    assert_eq!(quote["project_id"], project_id);
    assert_eq!(quote["has_project"], true);
    let project: (String, i64, Option<i64>, bool, i64, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT name, client_id, quote_id, billable, budget_amount, status FROM projects WHERE id = ?1",
                [project_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?)),
            )?)
        })
        .await;
    assert_eq!(project.0, "Fixed price project");
    assert_eq!(project.1, client);
    assert_eq!(project.2, Some(id));
    assert!(project.3);
    assert_eq!(project.4, 110 * 10_000);
    assert_eq!(project.5, "active");
    // Accepting again is refused.
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/accept"), json!({}))
            .await
            .status,
        409
    );
    let mails = app.mails().await.split_off(before);
    assert!(
        mails
            .iter()
            .any(|m| m.subject.contains("has been accepted"))
    );
}

#[tokio::test]
async fn rejecting_a_quote_and_expiring_it_release_the_stock() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    // Stock item, warehouse and stock on hand.
    let (item_id, warehouse_id) = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO stock_items (sku, name, unit, created_at, updated_at, created_by) VALUES ('SKU-1', 'Cable', 'pcs', ?1, ?1, 1)",
                [now],
            )?;
            let item_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO warehouses (name, code, created_at, updated_at, created_by) VALUES ('Main', 'MAIN', ?1, ?1, 1)",
                [now],
            )?;
            let warehouse_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, created_at, updated_at) VALUES (?1, ?2, 100000, ?3, ?3)",
                params![warehouse_id, item_id, now],
            )?;
            Ok((item_id, warehouse_id))
        })
        .await;
    app.write(|tx| {
        tx.set_setting("inventory_auto_reserve_on_quote_sent", "true")?;
        tx.set_setting("inventory_quote_reservation_expiry_days", "30")
    })
    .await;

    let make_stock_quote = |title: &str| {
        json!({
            "client_id": client,
            "title": title,
            "items": [{"description": "Cable", "quantity": 4, "unit_price": 25, "stock_item_id": item_id, "warehouse_id": warehouse_id}]
        })
    };
    let quote = new_quote(&admin, make_stock_quote("Stock quote one")).await;
    let id = quote["id"].as_i64().unwrap();
    let item = &quote["items"][0];
    assert_eq!(item["is_stock_item"], true);
    assert_eq!(item["stock_item_id"], item_id);
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id}/send"), json!({}))
            .await
            .status,
        200
    );
    let reserved = |qid: i64| {
        let app = &app;
        async move {
            app.read(move |r| {
                let mut q = r.prepare(
                    "SELECT status FROM stock_reservations WHERE reservation_type = 'quote' AND reservation_id = ?1 ORDER BY id",
                )?;
                let rows = q.query_map([qid], |x| x.get::<_, String>(0))?;
                Ok(rows.collect::<twb_core::rusqlite::Result<Vec<String>>>()?)
            })
            .await
        }
    };
    assert_eq!(reserved(id).await, vec!["reserved"]);
    let reply = admin.post(&format!("{BASE}/{id}/reject"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["quote"]["status"], "rejected");
    assert_eq!(reserved(id).await, vec!["cancelled"]);
    // An accepted quote cannot be rejected.
    let quote = new_quote(&admin, simple_quote(client, "Sent quote")).await;
    let id2 = quote["id"].as_i64().unwrap();
    admin.post(&format!("{BASE}/{id2}/send"), json!({})).await;
    admin.post(&format!("{BASE}/{id2}/accept"), json!({})).await;
    assert_eq!(
        admin
            .post(&format!("{BASE}/{id2}/reject"), json!({}))
            .await
            .status,
        409
    );

    // Expire cancels the reservation too.
    let quote = new_quote(&admin, make_stock_quote("Stock quote two")).await;
    let id3 = quote["id"].as_i64().unwrap();
    admin.post(&format!("{BASE}/{id3}/send"), json!({})).await;
    assert_eq!(reserved(id3).await, vec!["reserved"]);
    let expired = app
        .write(move |tx| twb_quotes::store::expire(tx, id3))
        .await;
    assert_eq!(expired.status, twb_quotes::rules::Status::Expired);
    assert_eq!(reserved(id3).await, vec!["cancelled"]);
}

#[tokio::test]
async fn a_sent_quote_reminds_the_team_at_seven_three_and_one_day() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Expiring",
            "valid_until": "2026-03-11",
            "items": [{"description": "Work", "quantity": 1, "unit_price": 100}]
        }),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    admin.post(&format!("{BASE}/{id}/send"), json!({})).await;
    // A draft that expires in 7 days is not reminded.
    let _draft = new_quote(
        &admin,
        json!({"client_id": client, "title": "Draft", "valid_until": "2026-03-11", "items": [{"description": "x", "unit_price": 1}]}),
    )
    .await;

    app.run_job("quotes.expiring").await;
    let before = app.mails().await.len();
    assert!(before >= 1);
    let subjects: Vec<String> = app.mails().await.into_iter().map(|m| m.subject).collect();
    assert!(
        subjects.iter().any(|s| s.contains("expires in 7 days")),
        "{subjects:?}"
    );
    // Running the job again on the same day sends nothing new.
    app.run_job("quotes.expiring").await;
    assert_eq!(app.mails().await.len(), before);

    set_valid_until(&app, id, "2026-03-07").await;
    app.run_job("quotes.expiring").await;
    let count = app.mails().await.len();
    assert!(
        app.mails()
            .await
            .iter()
            .any(|m| m.subject.contains("expires in 3 days"))
    );
    set_valid_until(&app, id, "2026-03-05").await;
    app.run_job("quotes.expiring").await;
    assert!(app.mails().await.len() > count);
    assert!(
        app.mails()
            .await
            .iter()
            .any(|m| m.subject.contains("expires in 1 day"))
    );
    let reminders: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM quote_reminders", [], |x| x.get(0))?))
        .await;
    assert_eq!(reminders, 3);
}

#[tokio::test]
async fn the_pdf_and_the_email_carry_the_quote_lines() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Printed quote",
            "valid_until": "2026-03-31",
            "items": [
                {"description": "Design", "quantity": 2, "unit_price": 50},
                {"line_kind": "expense", "display_name": "Travel", "description": "Train", "category": "travel", "unit_price": 20}
            ]
        }),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    let number = quote["quote_number"].as_str().unwrap().to_owned();
    let pdf = admin.get(&format!("{BASE}/{id}/pdf")).await;
    assert_eq!(pdf.status, 200, "{}", pdf.text());
    assert!(
        pdf.headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("application/pdf")
    );
    assert!(pdf.body.starts_with(b"%PDF"), "not a pdf");
    assert!(
        pdf.headers
            .get("content-disposition")
            .unwrap()
            .to_str()
            .unwrap()
            .contains(&number)
    );
    let letter = admin.get(&format!("{BASE}/{id}/pdf?size=Letter")).await;
    assert_eq!(letter.status, 200);
    assert!(letter.body.starts_with(b"%PDF"));
    // A wrong size falls back to the office paper.
    let wrong = admin.get(&format!("{BASE}/{id}/pdf?size=Huge")).await;
    assert_eq!(wrong.status, 200);
    assert!(wrong.body.starts_with(b"%PDF"));

    let before = app.mails().await.len();
    let reply = admin
        .post(&format!("{BASE}/{id}/send-email"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let mails = app.mails().await.split_off(before);
    assert_eq!(mails.len(), 1, "one mail to the client");
    let mail = &mails[0];
    assert_eq!(mail.to, vec!["client@example.test".to_owned()]);
    assert!(mail.subject.contains(&number));
    assert!(mail.text.contains(&number));
    assert!(mail.text.contains("Printed quote"));
    assert!(mail.html.as_deref().unwrap_or("").contains(&number));
    assert_eq!(mail.attachments.len(), 1);
    assert_eq!(mail.attachments[0].filename, format!("quote_{number}.pdf"));
    assert_eq!(mail.attachments[0].mime, "application/pdf");
    assert!(mail.attachments[0].bytes.starts_with(b"%PDF"));
    // Sending by e-mail does not change the status.
    assert_eq!(
        admin.get(&format!("{BASE}/{id}")).await.json["quote"]["status"],
        "draft"
    );
    // A custom recipient and message.
    let reply = admin
        .post(
            &format!("{BASE}/{id}/send-email"),
            json!({"recipient_email": "other@example.test", "custom_message": "See the attached offer"}),
        )
        .await;
    assert_eq!(reply.status, 200);
    let mails = app.mails().await;
    assert!(
        mails
            .iter()
            .any(|m| m.to == vec!["other@example.test".to_owned()]
                && m.text.contains("See the attached offer"))
    );

    // A client without an address needs one given.
    let client2 = app
        .write(|tx| {
            tx.execute(
                "INSERT INTO clients (name, created_at, updated_at) VALUES ('No Mail', ?1, ?1)",
                [tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let quote2 = new_quote(&admin, simple_quote(client2, "No address")).await;
    let id2 = quote2["id"].as_i64().unwrap();
    let reply = admin
        .post(&format!("{BASE}/{id2}/send-email"), json!({}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["fields"]["recipient_email"],
        "Recipient email address is required"
    );
}

#[tokio::test]
async fn the_old_rejected_and_expired_mails_still_go_out() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(&admin, simple_quote(client, "Old mails")).await;
    let id = quote["id"].as_i64().unwrap();
    let before = app.mails().await.len();
    app.write(move |tx| {
        let quote = twb_quotes::store::get(tx, id)?;
        twb_quotes::email::quote_rejected(tx, &quote)?;
        twb_quotes::email::quote_expired(tx, &quote)?;
        twb_quotes::email::quote_rejected_to_user(tx, &quote, quote.created_by)?;
        twb_quotes::email::quote_expired_to_user(tx, &quote, quote.created_by)?;
        Ok(())
    })
    .await;
    let mails = app.mails().await.split_off(before);
    assert!(mails.len() >= 4);
    assert!(
        mails
            .iter()
            .any(|m| m.subject.contains("has been rejected"))
    );
    assert!(mails.iter().any(|m| m.subject.contains("has expired")));
}

#[tokio::test]
async fn attachments_and_images_are_kept_downloaded_and_removed() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(&admin, simple_quote(client, "With files")).await;
    let id = quote["id"].as_i64().unwrap();

    let (ctype, body) = multipart(
        &[
            ("description", "Signed copy"),
            ("is_visible_to_client", "true"),
        ],
        "file",
        "receipt.pdf",
        "application/pdf",
        b"%PDF-1.4 test body",
    );
    let reply = admin
        .send(
            Method::POST,
            &format!("{BASE}/{id}/attachments"),
            &ctype,
            body,
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let attachment = &reply.json["attachment"];
    let aid = attachment["id"].as_i64().unwrap();
    assert_eq!(attachment["original_filename"], "receipt.pdf");
    assert_eq!(attachment["description"], "Signed copy");
    assert_eq!(attachment["is_visible_to_client"], true);
    assert_eq!(attachment["is_pdf"], true);
    assert_eq!(attachment["file_size"], 18);
    assert_eq!(
        attachment["download_url"],
        format!("/api/v1/quotes/attachments/{aid}/download")
    );

    let download = admin
        .get(&format!("/api/v1/quotes/attachments/{aid}/download"))
        .await;
    assert_eq!(download.status, 200);
    assert_eq!(download.body, b"%PDF-1.4 test body");
    let detail = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(detail.json["attachments"].as_array().unwrap().len(), 1);

    // A member who does not see the quote does not see the attachment.
    let member = app.member().await;
    assert_eq!(
        member
            .get(&format!("/api/v1/quotes/attachments/{aid}/download"))
            .await
            .status,
        404
    );

    // A forbidden file type is refused.
    let (ctype, body) = multipart(&[], "file", "run.exe", "application/octet-stream", b"MZ");
    let reply = admin
        .send(
            Method::POST,
            &format!("{BASE}/{id}/attachments"),
            &ctype,
            body,
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["code"], "validation_error");

    let reply = admin
        .post(
            &format!("/api/v1/quotes/attachments/{aid}/delete"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        admin
            .get(&format!("/api/v1/quotes/attachments/{aid}/download"))
            .await
            .status,
        404
    );

    // A decorative image, its properties, its base64 and its removal.
    let png = b"\x89PNG\r\n\x1a\nfake-png";
    let (ctype, body) = multipart(
        &[
            ("position_x", "10"),
            ("position_y", "20"),
            ("width", "50"),
            ("opacity", "0.5"),
            ("z_index", "2"),
        ],
        "file",
        "logo.png",
        "image/png",
        png,
    );
    let reply = admin
        .send(Method::POST, &format!("{BASE}/{id}/images"), &ctype, body)
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let image = &reply.json["image"];
    let iid = image["id"].as_i64().unwrap();
    assert_eq!(image["position_x"], json!(10));
    assert_eq!(image["position_y"], json!(20));
    assert_eq!(image["width"], json!(50));
    assert_eq!(image["opacity"], json!(0.5));
    assert_eq!(image["z_index"], 2);
    assert_eq!(image["is_image"], true);

    let data = admin
        .get(&format!("{BASE}/{id}/images/{iid}/base64?format=json"))
        .await;
    assert_eq!(data.status, 200);
    assert!(
        data.json["data_uri"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let inline = admin.get(&format!("{BASE}/{id}/images/{iid}/base64")).await;
    assert_eq!(inline.status, 200);
    assert_eq!(inline.body, png);

    let reply = admin
        .put(
            &format!("{BASE}/{id}/images/{iid}"),
            json!({"position_x": "30", "width": null}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["image"]["position_x"], json!(30));
    assert_eq!(reply.json["image"]["width"], json!(50));

    let reply = admin
        .post(
            &format!("{BASE}/{id}/images/{iid}/position"),
            json!({"opacity": "1", "z_index": 5}),
        )
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["image"]["opacity"], json!(1));
    assert_eq!(reply.json["image"]["z_index"], 5);

    let detail = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(detail.json["images"].as_array().unwrap().len(), 1);
    assert!(detail.json["images"][0].get("file_path").is_none());

    assert_eq!(
        admin
            .delete(&format!("{BASE}/{id}/images/{iid}"))
            .await
            .status,
        200
    );
    assert_eq!(
        admin
            .get(&format!("{BASE}/{id}/images/{iid}/base64"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn templates_are_created_listed_used_and_saved_from_a_quote() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let reply = admin
        .post(
            "/api/v1/quote-templates",
            json!({
                "name": "Standard consulting",
                "description": "For new clients",
                "default_tax_rate": 19,
                "default_currency_code": "USD",
                "default_payment_terms": "Net 30",
                "default_terms": "Standard terms",
                "default_valid_until_days": 45,
                "default_requires_approval": true,
                "default_approval_level": 2,
                "default_items": [
                    {"description": "Consulting", "quantity": 10, "unit_price": 100, "unit": "hours"},
                    {"description": "Setup", "quantity": 1, "unit_price": 250, "unit": null}
                ]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let template = &reply.json["template"];
    let tid = template["id"].as_i64().unwrap();
    assert_eq!(template["name"], "Standard consulting");
    assert_eq!(template["default_tax_rate"], json!(19));
    assert_eq!(template["default_currency_code"], "USD");
    assert_eq!(template["default_items"].as_array().unwrap().len(), 2);
    assert_eq!(template["usage_count"], 0);
    assert_eq!(template["is_public"], false);

    let list = admin.get("/api/v1/quote-templates").await;
    assert_eq!(list.json["templates"].as_array().unwrap().len(), 1);
    assert_eq!(
        admin.get("/api/v1/quote-templates?scope=public").await.json["templates"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        admin
            .get("/api/v1/quote-templates?scope=popular&limit=5")
            .await
            .json["templates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Another person does not see a private template.
    let member = app.member().await;
    assert_eq!(
        member
            .get(&format!("/api/v1/quote-templates/{tid}"))
            .await
            .status,
        404
    );
    // Make it public and they can read it.
    let reply = admin
        .put(
            &format!("/api/v1/quote-templates/{tid}"),
            json!({"is_public": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["template"]["is_public"], true);
    assert_eq!(
        member
            .get(&format!("/api/v1/quote-templates/{tid}"))
            .await
            .status,
        200
    );
    assert_eq!(
        member.get("/api/v1/quote-templates").await.json["templates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Apply the template to a quote.
    let quote = new_quote(
        &admin,
        json!({"client_id": client, "title": "From template", "items": [{"description": "Extra", "unit_price": 10}]}),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    let reply = admin
        .post(
            &format!("{BASE}/{id}/apply-template"),
            json!({"template_id": tid}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let quote = &reply.json["quote"];
    assert_eq!(quote["tax_rate"], json!(19));
    assert_eq!(quote["currency_code"], "USD");
    assert_eq!(quote["payment_terms"], "Net 30");
    assert_eq!(quote["terms"], "Standard terms");
    assert_eq!(quote["requires_approval"], true);
    assert_eq!(quote["approval_level"], 2);
    let items = quote["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    // 10 + 10*100 + 250 = 1260; 19% tax = 239.4; total 1499.4.
    assert_eq!(quote["subtotal"], json!(1260));
    assert_eq!(quote["tax_amount"], json!(239.4));
    assert_eq!(quote["total_amount"], json!(1499.4));
    let used = admin.get(&format!("/api/v1/quote-templates/{tid}")).await;
    assert_eq!(used.json["template"]["usage_count"], 1);

    // Save a quote as a template.
    let reply = admin
        .post(
            &format!("{BASE}/{id}/save-template"),
            json!({"name": "Saved from quote", "description": "Snapshot", "is_public": false}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let saved = &reply.json["template"];
    assert_eq!(saved["name"], "Saved from quote");
    assert_eq!(saved["default_tax_rate"], json!(19));
    assert_eq!(saved["default_valid_until_days"], 30);
    assert_eq!(saved["default_items"].as_array().unwrap().len(), 3);
    assert_eq!(saved["default_requires_approval"], true);
    let sid = saved["id"].as_i64().unwrap();
    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"quote.template.created".to_owned()));
    assert!(names.contains(&"quote.template.saved_from_quote".to_owned()));

    // Update and delete.
    let reply = admin
        .put(
            &format!("/api/v1/quote-templates/{sid}"),
            json!({"name": "Renamed"}),
        )
        .await;
    assert_eq!(reply.json["template"]["name"], "Renamed");
    assert_eq!(
        admin
            .delete(&format!("/api/v1/quote-templates/{sid}"))
            .await
            .status,
        200
    );
    assert_eq!(
        admin
            .get(&format!("/api/v1/quote-templates/{sid}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn duplicates_bulk_actions_and_versions_keep_the_quote() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Original",
            "valid_until": "2026-03-31",
            "requires_approval": true,
            "discount_type": "percentage",
            "discount_amount": 10,
            "items": [{"description": "A", "unit_price": 100}, {"description": "B", "unit_price": 50}]
        }),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    let reply = admin
        .post(&format!("{BASE}/{id}/duplicate"), json!({}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let copy = &reply.json["quote"];
    let copy_id = copy["id"].as_i64().unwrap();
    assert_eq!(copy["status"], "draft");
    assert_eq!(copy["title"], "Original");
    assert_eq!(copy["requires_approval"], false);
    assert_eq!(copy["approval_status"], "not_required");
    assert_eq!(copy["valid_until"], "2026-04-03");
    assert_eq!(copy["items"].as_array().unwrap().len(), 2);
    assert_eq!(copy["total_amount"], quote["total_amount"]);
    assert_ne!(copy["quote_number"], quote["quote_number"]);

    // Versions: snapshots with the fields that changed, newest first.
    let uid = admin.user_id;
    app.write(move |tx| {
        let quote = twb_quotes::store::get(tx, id)?;
        twb_quotes::store::create_version(
            tx,
            &quote,
            uid,
            Some("first"),
            Some(&["title", "items"]),
        )?;
        twb_quotes::store::create_version(tx, &quote, uid, Some("second"), None)?;
        Ok(())
    })
    .await;
    let versions = admin.get(&format!("{BASE}/{id}/versions")).await;
    assert_eq!(versions.status, 200, "{}", versions.json);
    let list = versions.json["versions"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["version_number"], 2);
    assert_eq!(list[1]["version_number"], 1);
    assert_eq!(list[1]["fields_changed"], json!(["title", "items"]));
    assert_eq!(list[1]["quote_data"]["title"], "Original");
    let latest = app
        .read(move |r| twb_quotes::store::latest_version(r, id))
        .await
        .unwrap();
    assert_eq!(latest.version_number, 2);

    // Bulk actions.
    let draft = new_quote(&admin, simple_quote(client, "Bulk one")).await;
    let draft_id = draft["id"].as_i64().unwrap();
    let waiting = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Bulk two",
            "requires_approval": true,
            "items": [{"description": "x", "unit_price": 10}]
        }),
    )
    .await;
    let waiting_id = waiting["id"].as_i64().unwrap();
    let reply = admin
        .post(
            "/api/v1/quotes/bulk-action",
            json!({"action": "mark_sent", "quote_ids": [draft_id, waiting_id]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success_count"], 1);
    assert_eq!(reply.json["error_count"], 1);
    assert_eq!(
        admin.get(&format!("{BASE}/{draft_id}")).await.json["quote"]["status"],
        "sent"
    );
    let reply = admin
        .post(
            "/api/v1/quotes/bulk-action",
            json!({"action": "duplicate", "quote_ids": [draft_id]}),
        )
        .await;
    assert_eq!(reply.json["success_count"], 1);
    // Deleting a sent quote is refused in the bulk action.
    let reply = admin
        .post(
            "/api/v1/quotes/bulk-action",
            json!({"action": "delete", "quote_ids": [draft_id, waiting_id]}),
        )
        .await;
    assert_eq!(reply.json["success_count"], 1);
    assert_eq!(reply.json["error_count"], 1);
    assert_eq!(admin.get(&format!("{BASE}/{waiting_id}")).await.status, 404);
    assert_eq!(admin.get(&format!("{BASE}/{draft_id}")).await.status, 200);
    assert_eq!(
        admin
            .post(
                "/api/v1/quotes/bulk-action",
                json!({"action": "nope", "quote_ids": [draft_id]})
            )
            .await
            .status,
        400
    );
    let _ = copy_id;
}

#[tokio::test]
async fn the_pdf_layout_saves_resets_exports_imports_and_previews() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let layout = admin.get("/api/v1/quote-pdf-layout?size=A4").await;
    assert_eq!(layout.status, 200, "{}", layout.json);
    assert_eq!(layout.json["page_size"], "A4");
    assert_eq!(layout.json["sizes"].as_array().unwrap().len(), 6);
    let template = &layout.json["template"];
    assert_eq!(template["page_size"], "A4");
    let mut json_value = template["template_json"].clone();
    assert!(json_value["page"].is_object());
    let elements = json_value["elements"].as_array().unwrap();
    assert!(!elements.is_empty());
    json_value["elements"].as_array_mut().unwrap().push(json!({
        "type": "text", "x": 10, "y": 10, "text": "CUSTOM MARK", "width": 200,
        "style": {"font": "Helvetica", "size": 12, "color": "#000000", "align": "left"}
    }));

    // A manager without manage_settings may not change the layout.
    let manager = app.manager().await;
    assert_eq!(manager.get("/api/v1/quote-pdf-layout").await.status, 403);

    let reply = admin
        .put(
            "/api/v1/quote-pdf-layout",
            json!({
                "page_size": "A4",
                "template_json": json_value,
                "template_html": "<p>x</p>",
                "template_css": "body{}",
                "design_json": "{}",
                "date_format": "%Y-%m-%d"
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let saved = &reply.json["template"];
    assert_eq!(saved["date_format"], "%Y-%m-%d");
    assert_eq!(saved["template_html"], "<p>x</p>");
    assert_eq!(saved["template_json"]["page"]["size"], "A4");
    assert_eq!(saved["template_json"]["page"]["width"], json!(210.0));
    assert_eq!(saved["template_json"]["page"]["height"], json!(297.0));
    assert!(
        saved["template_json_text"]
            .as_str()
            .unwrap()
            .contains("CUSTOM MARK")
    );

    // A bad JSON is refused.
    let reply = admin
        .put(
            "/api/v1/quote-pdf-layout",
            json!({"page_size": "A4", "template_json": "not json"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    let reply = admin
        .put(
            "/api/v1/quote-pdf-layout",
            json!({"page_size": "A4", "template_json": {"elements": []}}),
        )
        .await;
    assert_eq!(reply.status, 400);

    // Export is a JSON file.
    let exported = admin.get("/api/v1/quote-pdf-layout/export-json/A4").await;
    assert_eq!(exported.status, 200, "{}", exported.text());
    let parsed: Value = serde_json::from_slice(&exported.body).unwrap();
    assert_eq!(parsed["page"]["size"], "A4");
    assert!(exported.text().contains("CUSTOM MARK"));

    // Import with a page size taken from the JSON.
    let (ctype, body) = multipart(
        &[],
        "json_file",
        "template.json",
        "application/json",
        br#"{"page":{"size":"Letter","margin":{"top":20,"right":20,"bottom":20,"left":20}},"elements":[{"type":"text","x":10,"y":10,"text":"IMPORTED","width":100}]}"#,
    );
    let reply = admin
        .send(
            Method::POST,
            "/api/v1/quote-pdf-layout/import-json",
            &ctype,
            body,
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["template"]["page_size"], "Letter");
    assert_eq!(
        reply.json["template"]["template_json"]["page"]["width"],
        json!(216.0)
    );
    assert!(reply.text().contains("IMPORTED"));

    // Preview renders a PDF with a quote.
    let quote = new_quote(&admin, simple_quote(client, "Preview quote")).await;
    let qid = quote["id"].as_i64().unwrap();
    let preview = admin
        .post(
            "/api/v1/quote-pdf-layout/preview",
            json!({"page_size": "A4", "template_json": saved["template_json"], "quote_id": qid}),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.text());
    assert!(
        preview
            .headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("application/pdf")
    );
    assert!(preview.body.starts_with(b"%PDF"));
    // Preview without a quote uses a sample.
    let sample = admin
        .post(
            "/api/v1/quote-pdf-layout/preview",
            json!({"page_size": "A4"}),
        )
        .await;
    assert_eq!(sample.status, 200);
    assert!(sample.body.starts_with(b"%PDF"));
    assert_eq!(
        admin
            .post(
                "/api/v1/quote-pdf-layout/preview",
                json!({"quote_id": 999_999, "template_json": saved["template_json"]})
            )
            .await
            .status,
        404
    );

    // Reset puts the default layout back.
    let reply = admin
        .post("/api/v1/quote-pdf-layout/reset?size=A4", json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let reset = &reply.json["template"];
    assert_eq!(reset["template_html"], "");
    assert_eq!(reset["template_css"], "");
    assert!(
        !reset["template_json_text"]
            .as_str()
            .unwrap()
            .contains("CUSTOM MARK")
    );
    assert!(
        !reset["template_json"]["elements"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn the_client_portal_shows_signs_and_rejects_visible_quotes() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    // A portal user belongs to the client.
    let portal = app.member().await;
    let portal_id = portal.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1 WHERE id = ?2",
            params![client, portal_id],
        )?;
        Ok(())
    })
    .await;
    let other = app.member().await;
    assert_eq!(other.get("/api/v1/client-portal/quotes").await.status, 403);

    let quote = new_quote(&admin, simple_quote(client, "For the portal")).await;
    let id = quote["id"].as_i64().unwrap();
    assert_eq!(
        portal.get("/api/v1/client-portal/quotes").await.json["quotes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        portal
            .get(&format!("/api/v1/client-portal/quotes/{id}"))
            .await
            .status,
        404
    );

    // A notification preference and a contact: making the quote visible tells the client.
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO client_notification_preferences (client_id, created_at, updated_at) VALUES (?1, ?2, ?2)",
            params![client, tx.now()],
        )?;
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, is_active, created_by, created_at, updated_at)
             VALUES (?1, 'Pat', 'Client', 'pat@example.test', 1, ?2, ?3, ?3)",
            params![client, portal_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let before = app.mails().await.len();
    let reply = admin
        .put(&format!("{BASE}/{id}"), json!({"visible_to_client": true}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mails = app.mails().await.split_off(before);
    assert!(
        mails
            .iter()
            .any(|m| m.to == vec!["pat@example.test".to_owned()])
    );
    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"quote.available".to_owned()));

    // The portal sees the client's visible quote and its amounts.
    let list = portal.get("/api/v1/client-portal/quotes").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["quotes"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["quotes"][0]["total_amount"], json!(100));
    let detail = portal
        .get(&format!("/api/v1/client-portal/quotes/{id}"))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["quote"]["items"][0]["unit_price"], json!(100));

    // Visible attachments only.
    let (ctype, body) = multipart(
        &[("is_visible_to_client", "true")],
        "file",
        "offer.pdf",
        "application/pdf",
        b"%PDF-1.4 offer",
    );
    admin
        .send(
            Method::POST,
            &format!("{BASE}/{id}/attachments"),
            &ctype,
            body,
        )
        .await;
    let (ctype, body) = multipart(
        &[("is_visible_to_client", "false")],
        "file",
        "internal.pdf",
        "application/pdf",
        b"%PDF-1.4 internal",
    );
    admin
        .send(
            Method::POST,
            &format!("{BASE}/{id}/attachments"),
            &ctype,
            body,
        )
        .await;
    let portal_base = BASE.replace("/quotes", "/client-portal/quotes");
    let detail = portal.get(&format!("{portal_base}/{id}")).await;
    assert_eq!(detail.json["attachments"].as_array().unwrap().len(), 1);
    assert_eq!(
        detail.json["attachments"][0]["original_filename"],
        "offer.pdf"
    );

    // Accept.
    let before = app.mails().await.len();
    let reply = portal
        .post(
            &format!("/api/v1/client-portal/quotes/{id}/accept"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let quote = &reply.json["quote"];
    assert_eq!(quote["status"], "accepted");
    assert!(quote.get("accepted_by").is_none());
    assert!(quote.get("created_by").is_none());
    let mails = app.mails().await.split_off(before);
    assert!(
        mails
            .iter()
            .any(|m| m.subject.contains("Accepted by Client"))
    );

    // Sign and accept.
    let quote2 = new_quote(&admin, simple_quote(client, "Signed quote")).await;
    let id2 = quote2["id"].as_i64().unwrap();
    admin.post(&format!("{BASE}/{id2}/send"), json!({})).await;
    admin
        .put(&format!("{BASE}/{id2}"), json!({"visible_to_client": true}))
        .await;
    let bad = portal
        .post(
            &format!("/api/v1/client-portal/quotes/{id2}/sign"),
            json!({"signature_data": "not a signature"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert_eq!(
        bad.json["fields"]["signature_data"],
        "A signature is required to accept this quote."
    );
    let reply = portal
        .post(
            &format!("/api/v1/client-portal/quotes/{id2}/sign"),
            json!({"signature_data": "data:image/png;base64,AAAA", "signed_by_name": "Pat Client"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let quote = &reply.json["quote"];
    assert_eq!(quote["status"], "accepted");
    assert_eq!(quote["is_signed"], true);
    assert_eq!(quote["signed_by_name"], "Pat Client");
    assert_eq!(quote["signed_by_email"], "client@example.test");
    assert!(quote.get("signed_ip").is_none());
    assert_eq!(quote["signature_data"], "data:image/png;base64,AAAA");

    // Signing an expired quote is refused.
    let quote_expired = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Old offer",
            "valid_until": "2026-03-01",
            "visible_to_client": true,
            "items": [{"description": "Work", "unit_price": 10}]
        }),
    )
    .await;
    let expired_id = quote_expired["id"].as_i64().unwrap();
    admin
        .post(&format!("{BASE}/{expired_id}/send"), json!({}))
        .await;
    let reply = portal
        .post(
            &format!("/api/v1/client-portal/quotes/{expired_id}/sign"),
            json!({"signature_data": "data:image/png;base64,AAAA"}),
        )
        .await;
    assert_eq!(reply.status, 409);

    // Reject with a reason.
    let quote3 = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Too costly",
            "visible_to_client": true,
            "items": [{"description": "Work", "unit_price": 10}]
        }),
    )
    .await;
    let id3 = quote3["id"].as_i64().unwrap();
    let before = app.mails().await.len();
    let reply = portal
        .post(
            &format!("/api/v1/client-portal/quotes/{id3}/reject"),
            json!({"reason": "Too expensive"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["quote"]["status"], "rejected");
    assert!(reply.json["quote"].get("rejection_reason").is_none());
    let stored = admin.get(&format!("{BASE}/{id3}")).await;
    assert_eq!(stored.json["quote"]["rejection_reason"], "Too expensive");
    let mails = app.mails().await.split_off(before);
    let mail = mails
        .iter()
        .find(|m| m.subject.contains("Rejected by Client"))
        .expect("rejection mail");
    assert!(mail.html.as_deref().unwrap_or("").contains("Too expensive"));
}

#[tokio::test]
async fn a_client_never_reaches_the_quotes_of_another_client() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let second = make_client(&app, "Second Client").await;
    let portal = app.member().await;
    let portal_id = portal.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1 WHERE id = ?2",
            params![second, portal_id],
        )?;
        Ok(())
    })
    .await;
    let quote = new_quote(&admin, simple_quote(client, "For the first client")).await;
    let id = quote["id"].as_i64().unwrap();
    let reply = admin
        .put(&format!("{BASE}/{id}"), json!({"visible_to_client": true}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let status = admin.get(&format!("{BASE}/{id}")).await.json["quote"]["status"].clone();

    let list = portal.get("/api/v1/client-portal/quotes").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["quotes"], json!([]));
    let door = format!("/api/v1/client-portal/quotes/{id}");
    assert_eq!(portal.get(&door).await.status, 404);
    for (action, body) in [
        ("accept", json!({})),
        ("reject", json!({"reason": "no"})),
        (
            "sign",
            json!({"signature_data": "data:image/png;base64,iVBORw0KGgo=", "signed_by_name": "X"}),
        ),
    ] {
        let reply = portal.post(&format!("{door}/{action}"), body).await;
        assert_eq!(reply.status, 404, "{action}: {}", reply.json);
    }
    let after = admin.get(&format!("{BASE}/{id}")).await.json["quote"]["status"].clone();
    assert_eq!(after, status);
}

#[tokio::test]
async fn settings_and_the_module_switch_work() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let page = "/api/v1/settings/quotes";
    assert_eq!(admin.get(page).await.json, json!({"ui_show_quotes": true}));
    assert_eq!(
        admin.put(page, json!({"ui_show_quotes": false})).await.json,
        json!({"ui_show_quotes": false})
    );
    // Each person has their own switch.
    let other = app.admin().await;
    assert_eq!(other.get(page).await.json, json!({"ui_show_quotes": true}));
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["quotes"]"#))
        .await;
    let off = admin.get(BASE).await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
    app.write(|tx| tx.set_setting("disabled_module_ids", "[]"))
        .await;
    let quote = new_quote(&admin, simple_quote(client, "Back on")).await;
    let id = quote["id"].as_i64().unwrap();
    assert_eq!(admin.get(&format!("{BASE}/{id}")).await.status, 200);
}
