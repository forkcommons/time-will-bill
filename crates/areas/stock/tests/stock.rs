//! The rules and doors of the stock area, through the real API.

use twb_core::Dec4;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, Reply, TestApp};

const ITEMS: &str = "/api/v1/inventory/items";
const WAREHOUSES: &str = "/api/v1/inventory/warehouses";
const MOVEMENTS: &str = "/api/v1/inventory/movements";
const TRANSFERS: &str = "/api/v1/inventory/transfers";
const SUPPLIERS: &str = "/api/v1/inventory/suppliers";
const ORDERS: &str = "/api/v1/inventory/purchase-orders";
const RESERVATIONS: &str = "/api/v1/inventory/reservations";

async fn app() -> TestApp {
    TestApp::new(vec![twb_stock::area(), twb_prices::area()]).await
}

fn dec(text: &str) -> Dec4 {
    Dec4::parse(text).expect("number")
}

async fn ok_json(reply: Reply, status: u16) -> Value {
    assert_eq!(reply.status, status, "{}", reply.json);
    reply.json
}

async fn new_item(who: &Client, body: Value) -> Value {
    let reply = who.post(ITEMS, body).await;
    ok_json(reply, 201).await["item"].clone()
}

async fn new_warehouse(who: &Client, code: &str, name: &str) -> i64 {
    let reply = who
        .post(WAREHOUSES, json!({"code": code, "name": name}))
        .await;
    ok_json(reply, 201).await["warehouse"]["id"]
        .as_i64()
        .unwrap()
}

async fn new_supplier(who: &Client, code: &str, name: &str) -> i64 {
    let reply = who
        .post(SUPPLIERS, json!({"code": code, "name": name}))
        .await;
    ok_json(reply, 201).await["supplier"]["id"]
        .as_i64()
        .unwrap()
}

async fn move_stock(who: &Client, body: Value) -> Reply {
    who.post(MOVEMENTS, body).await
}

async fn seed_client_project(app: &TestApp) {
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_at, updated_at) VALUES (1, 'Acme', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, status, created_at, updated_at)
             VALUES (1, 'Lease', 1, 'active', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn stock_items_are_coded_uppercase_and_kept_unique() {
    let app = app().await;
    let admin = app.admin().await;
    let item = new_item(
        &admin,
        json!({
            "sku": "  lap-001 ",
            "name": " Laptop ",
            "category": "Electronics",
            "unit": "pcs",
            "default_cost": "4.00",
            "default_price": 10,
            "barcode": "4006381333931",
            "reorder_point": "2.5",
            "reorder_quantity": "10",
        }),
    )
    .await;
    assert_eq!(item["sku"], "LAP-001");
    assert_eq!(item["name"], "Laptop");
    assert_eq!(item["default_cost"], json!(4));
    assert_eq!(item["default_price"], json!(10));
    assert_eq!(item["reorder_point"], json!(2.5));
    assert_eq!(item["currency_code"], "EUR");
    assert_eq!(item["is_active"], true);
    assert_eq!(item["is_trackable"], true);
    assert_eq!(item["is_low_stock"], false);
    assert_eq!(item["total_quantity_on_hand"], json!(0));
    let id = item["id"].as_i64().unwrap();

    // Another item with the same SKU is refused.
    let reply = admin
        .post(ITEMS, json!({"sku": "LAP-001", "name": "Second"}))
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(
        reply.json["fields"]["sku"],
        "SKU already exists. Please use a different SKU."
    );

    // Update one field; the other fields stay.
    let reply = admin
        .put(
            &format!("{ITEMS}/{id}"),
            json!({"name": "Laptop Pro", "default_price": "12.50", "notes": "  new  "}),
        )
        .await;
    let updated = ok_json(reply, 200).await["item"].clone();
    assert_eq!(updated["name"], "Laptop Pro");
    assert_eq!(updated["default_price"], json!(12.5));
    assert_eq!(updated["notes"], "new");
    assert_eq!(updated["sku"], "LAP-001");

    // Search, filter and a second item.
    new_item(
        &admin,
        json!({"sku": "MON-01", "name": "Monitor", "category": "Electronics", "barcode": "999"}),
    )
    .await;
    let list = ok_json(admin.get(ITEMS).await, 200).await;
    assert_eq!(list["total"], 2);
    assert_eq!(list["pagination"]["total"], 2);
    assert_eq!(list["items"][0]["sku"], "LAP-001");
    let found = ok_json(admin.get(&format!("{ITEMS}?q=mon")).await, 200).await;
    assert_eq!(found["total"], 1);
    assert_eq!(found["items"][0]["sku"], "MON-01");
    let found = ok_json(
        admin
            .get(&format!("{ITEMS}?search=999&category=Electronics"))
            .await,
        200,
    )
    .await;
    assert_eq!(found["total"], 1);
    let screen = ok_json(
        admin
            .get("/api/inventory/stock-items/search?search=lap")
            .await,
        200,
    )
    .await;
    assert_eq!(screen["items"][0]["sku"], "LAP-001");
    assert_eq!(screen["items"][0]["default_price"], json!(12.5));

    // Deactivate, and the active filter hides it.
    let reply = admin.delete(&format!("{ITEMS}/{id}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Stock item deactivated successfully");
    let list = ok_json(admin.get(ITEMS).await, 200).await;
    assert_eq!(list["total"], 1);
    let all = ok_json(admin.get(&format!("{ITEMS}?active=false")).await, 200).await;
    assert_eq!(all["total"], 2);

    // Availability across warehouses and the two availability doors.
    let availability = ok_json(admin.get(&format!("{ITEMS}/{id}/availability")).await, 200).await;
    assert_eq!(availability["item_sku"], "LAP-001");
    assert_eq!(availability["availability"].as_array().unwrap().len(), 0);

    // A missing item is 404.
    assert_eq!(admin.get(&format!("{ITEMS}/999")).await.status, 404);
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let admin = app.admin().await;
    let reply = admin.post(ITEMS, json!({"name": "No SKU"})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "Missing required fields: sku");
    let reply = admin.post(ITEMS, json!({"sku": "", "name": "x"})).await;
    assert_eq!(reply.status, 400);
    let reply = admin.post(WAREHOUSES, json!({"name": "No code"})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "Missing required fields: code");
    let reply = admin.post(SUPPLIERS, json!({"code": "S1"})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "Missing required fields: name");

    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "A1", "name": "A", "default_cost": "5.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    // Same warehouse twice.
    let reply = admin
        .post(
            TRANSFERS,
            json!({"stock_item_id": item_id, "from_warehouse_id": wh, "to_warehouse_id": wh, "quantity": 1}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(
        reply.json["error"],
        "Source and destination warehouses must be different"
    );
    // Missing fields say which.
    let reply = admin
        .post(TRANSFERS, json!({"stock_item_id": item_id}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["fields"]["quantity"], "Required");
    assert_eq!(reply.json["fields"]["from_warehouse_id"], "Required");
    // A movement with a zero cost and no warehouse.
    let reply = admin.post(ORDERS, json!({})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "supplier_id is required");
    // Bad quantity on a purchase order item.
    let supplier = new_supplier(&admin, "SUP-1", "Supplier").await;
    let reply = admin
        .post(
            ORDERS,
            json!({"supplier_id": supplier, "items": [{"description": "Part", "quantity_ordered": 0, "unit_cost": 1}]}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "quantity_ordered must be greater than zero"
    );
    let reply = admin
        .post(
            ORDERS,
            json!({"supplier_id": supplier, "items": [{"description": " ", "quantity_ordered": 1, "unit_cost": 1}]}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Each item requires a non-empty description"
    );
    // Duplicate warehouse code.
    let reply = admin
        .post(WAREHOUSES, json!({"code": "wh1", "name": "Again"}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Warehouse with code 'WH1' already exists"
    );
}

#[tokio::test]
async fn a_person_without_permission_is_refused() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(&admin, json!({"sku": "A1", "name": "A"})).await;
    let item_id = item["id"].as_i64().unwrap();

    let viewer = app.role("viewer").await;
    // A viewer may look at items and levels...
    assert_eq!(viewer.get(ITEMS).await.status, 200);
    assert_eq!(
        viewer.get("/api/v1/inventory/stock-levels").await.status,
        200
    );
    // ...but may not change them.
    let reply = viewer.post(ITEMS, json!({"sku": "B", "name": "B"})).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    let reply = viewer
        .post(
            MOVEMENTS,
            json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 1}),
        )
        .await;
    assert_eq!(reply.status, 403);
    assert_eq!(
        viewer.delete(&format!("{ITEMS}/{item_id}")).await.status,
        403
    );
    assert_eq!(admin.get(ITEMS).await.status, 200);
}

#[tokio::test]
async fn prices_and_costs_are_hidden_without_permission() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "A1", "name": "A", "default_cost": "4.00", "default_price": "10.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    let reply = move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 2, "unit_cost": "4.00"}),
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.json);

    let clerk = app
        .with_permissions(&[
            "view_inventory",
            "view_stock_levels",
            "view_stock_history",
            "view_inventory_reports",
        ])
        .await;
    let seen = ok_json(clerk.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    assert!(seen["item"]["default_price"].is_null());
    assert!(seen["item"]["default_cost"].is_null());
    assert!(seen["recent_movements"][0]["unit_cost"].is_null());
    let admin_seen = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    assert_eq!(admin_seen["item"]["default_price"], json!(10));
    assert_eq!(admin_seen["item"]["default_cost"], json!(4));

    let report = ok_json(clerk.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert!(report["total_value"].is_null());
    assert!(report["item_details"][0]["cost"].is_null());
    assert!(report["item_details"][0]["value"].is_null());
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(8));
    assert_eq!(report["item_details"][0]["value"], json!(8));

    // CSV exports drop the money columns for the clerk.
    let csv = clerk
        .get("/api/v1/inventory/reports/valuation/export.csv")
        .await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    assert!(
        !text.contains("unit_cost") && !text.contains("total_value"),
        "{text}"
    );
    let csv = admin
        .get("/api/v1/inventory/reports/valuation/export.csv")
        .await;
    assert!(csv.text().contains("unit_cost,total_value"));
    let csv = clerk.get("/api/v1/inventory/movements/export.csv").await;
    assert!(!csv.text().contains("unit_cost"));
}

#[tokio::test]
async fn a_null_price_sent_back_keeps_the_stored_value() {
    let app = app().await;
    let admin = app.admin().await;
    let item = new_item(
        &admin,
        json!({"sku": "A1", "name": "A", "default_cost": "4.00", "default_price": "10.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    let clerk = app
        .with_permissions(&["view_inventory", "manage_stock_items"])
        .await;
    let seen = ok_json(clerk.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    assert!(seen["item"]["default_price"].is_null());
    // The clerk edits the name and sends the hidden prices back as null.
    let reply = clerk
        .put(
            &format!("{ITEMS}/{item_id}"),
            json!({"name": "Renamed", "default_price": null, "default_cost": null}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let after = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    assert_eq!(after["item"]["name"], "Renamed");
    assert_eq!(after["item"]["default_price"], json!(10));
    assert_eq!(after["item"]["default_cost"], json!(4));
}

#[tokio::test]
async fn suppliers_and_their_item_links_are_saved_and_deactivated() {
    let app = app().await;
    let admin = app.admin().await;
    let sup_a = new_supplier(&admin, "sup-1", "First Supply").await;
    let sup_b = new_supplier(&admin, "SUP-2", "Second Supply").await;
    let sup_a_row = ok_json(admin.get(&format!("{SUPPLIERS}/{sup_a}")).await, 200).await;
    assert_eq!(sup_a_row["supplier"]["code"], "SUP-1");
    assert_eq!(sup_a_row["supplier"]["currency_code"], "EUR");

    let reply = admin
        .put(
            &format!("{SUPPLIERS}/{sup_b}"),
            json!({"email": "orders@example.test", "payment_terms": "Net 30", "currency_code": "usd"}),
        )
        .await;
    let sup_b_row = ok_json(reply, 200).await["supplier"].clone();
    assert_eq!(sup_b_row["email"], "orders@example.test");
    assert_eq!(sup_b_row["currency_code"], "USD");

    let item = new_item(
        &admin,
        json!({
            "sku": "PART-1",
            "name": "Part",
            "default_cost": "2.00",
            "suppliers": [
                {"supplier_id": sup_a, "supplier_sku": "A-1", "unit_cost": "1.90", "minimum_order_quantity": "5", "lead_time_days": 4, "is_preferred": true},
                {"supplier_id": sup_b, "supplier_sku": "B-1", "unit_cost": "2.10"}
            ]
        }),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    let detail = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    let links = detail["suppliers"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0]["supplier_code"], "SUP-1");
    assert_eq!(links[0]["is_preferred"], true);
    assert_eq!(links[0]["unit_cost"], json!(1.9));
    assert_eq!(links[0]["minimum_order_quantity"], json!(5));
    assert_eq!(links[0]["lead_time_days"], 4);
    let link_b = links[1]["id"].as_i64().unwrap();

    // The supplier's own list has the nested item.
    let listed = ok_json(
        admin.get(&format!("{SUPPLIERS}/{sup_a}/stock-items")).await,
        200,
    )
    .await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["items"][0]["stock_item"]["sku"], "PART-1");

    // Update: keep only supplier B's link.
    let reply = admin
        .put(
            &format!("{ITEMS}/{item_id}"),
            json!({"suppliers": [{"id": link_b, "supplier_id": sup_b, "supplier_sku": "B-2", "unit_cost": "2.00"}]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let detail = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    let links = detail["suppliers"].as_array().unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["supplier_sku"], "B-2");

    // Deactivate a supplier.
    let reply = admin.delete(&format!("{SUPPLIERS}/{sup_b}")).await;
    assert_eq!(reply.json["message"], "Supplier deactivated successfully");
    let list = ok_json(admin.get(SUPPLIERS).await, 200).await;
    assert_eq!(list["total"], 1);
    let all = ok_json(admin.get(&format!("{SUPPLIERS}?active=false")).await, 200).await;
    assert_eq!(all["total"], 2);
}

#[tokio::test]
async fn warehouses_soft_and_hard_delete() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "wh-1", "Main").await;
    let row = ok_json(admin.get(&format!("{WAREHOUSES}/{wh}")).await, 200).await;
    assert_eq!(row["warehouse"]["code"], "WH-1");
    let reply = admin
        .put(
            &format!("{WAREHOUSES}/{wh}"),
            json!({"name": "Main Store", "contact_email": "store@example.test"}),
        )
        .await;
    let row = ok_json(reply, 200).await;
    assert_eq!(row["warehouse"]["name"], "Main Store");
    assert_eq!(row["warehouse"]["contact_email"], "store@example.test");

    let item = new_item(&admin, json!({"sku": "A1", "name": "A"})).await;
    let item_id = item["id"].as_i64().unwrap();
    let reply = move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 1}),
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.json);

    // With stock: hard delete refused, soft delete works.
    let reply = admin.delete(&format!("{WAREHOUSES}/{wh}?hard=true")).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    let reply = admin.delete(&format!("{WAREHOUSES}/{wh}")).await;
    let row = ok_json(reply, 200).await;
    assert_eq!(row["message"], "Warehouse deactivated successfully");
    assert_eq!(row["warehouse"]["is_active"], false);

    // An empty warehouse can be deleted.
    let empty = new_warehouse(&admin, "WH-2", "Empty").await;
    let reply = admin
        .delete(&format!("{WAREHOUSES}/{empty}?hard=true"))
        .await;
    assert_eq!(reply.json["message"], "Warehouse deleted successfully");
    assert_eq!(
        admin.get(&format!("{WAREHOUSES}/{empty}")).await.status,
        404
    );
}

#[tokio::test]
async fn incoming_movements_and_fifo_layers_value_stock_by_hand_sums() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main Warehouse").await;
    let item = new_item(
        &admin,
        json!({"sku": "PEN", "name": "Pen", "default_cost": "4.00", "default_price": "10.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();

    // 10 at 4.00 and 5 at 6.00: 40 + 30 = 70.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 10, "unit_cost": "4.00", "reason": "First"}),
    )
    .await;
    let first = ok_json(reply, 201).await;
    assert_eq!(first["movement"]["quantity"], json!(10));
    assert_eq!(first["updated_stock"]["quantity_on_hand"], json!(10));
    let api_av = ok_json(
        admin.get(&format!("{ITEMS}/{item_id}/availability")).await,
        200,
    )
    .await;
    assert_eq!(api_av["availability"][0]["quantity_on_hand"], json!(10));
    assert_eq!(api_av["availability"][0]["warehouse_code"], "WH1");
    let screen_av = ok_json(
        admin
            .get(&format!(
                "/api/inventory/stock-items/{item_id}/availability?warehouse_id={wh}"
            ))
            .await,
        200,
    )
    .await;
    assert_eq!(
        screen_av["availability"][0]["quantity_available"],
        json!(10)
    );
    let reply = move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 5, "unit_cost": "6.00"}),
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.json);

    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(70));
    assert_eq!(report["item_details"][0]["quantity"], json!(15));
    assert_eq!(report["item_details"][0]["cost"], json!(4.6667));
    assert_eq!(
        report["by_warehouse"]["Main Warehouse (WH1)"]["value"],
        json!(70)
    );
    assert_eq!(report["by_category"]["Uncategorized"]["value"], json!(70));

    // Sell 12: 10 from the first layer at 4.00 and 2 from the second at 6.00 = 52.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "sale", "stock_item_id": item_id, "warehouse_id": wh, "quantity": -12}),
    )
    .await;
    let sale = ok_json(reply, 201).await;
    assert_eq!(sale["updated_stock"]["quantity_on_hand"], json!(3));
    assert_eq!(sale["movement"]["average_cost"], json!(4.33));
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(18));
    assert_eq!(report["item_details"][0]["quantity"], json!(3));
    assert_eq!(report["item_details"][0]["cost"], json!(6));

    // Devalue the 3 remaining at 50 percent off the default cost (4.00 -> 2.00).
    let reply = move_stock(
        &admin,
        json!({"movement_type": "devaluation", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 3, "devalue_method": "percent", "devalue_percent": 50}),
    )
    .await;
    let devalued = ok_json(reply, 201).await;
    assert_eq!(
        devalued["message"],
        "Stock devaluation recorded successfully"
    );
    assert_eq!(devalued["movement"]["unit_cost"], json!(2));
    let detail = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    let lots = detail["lots"][0]["lots"].as_array().unwrap();
    assert_eq!(lots.len(), 1);
    assert_eq!(lots[0]["quantity"], json!(3));
    assert_eq!(lots[0]["unit_cost"], json!(2));
    assert_eq!(lots[0]["lot_type"], "devalued");
    assert_eq!(lots[0]["devaluation_percentage"], json!(50));
    assert_eq!(lots[0]["is_devalued"], true);
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(6));
    // The stock level itself did not change by the devaluation.
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_on_hand"], json!(3));
}

#[tokio::test]
async fn a_movement_consumes_the_oldest_layers_first_and_refuses_insufficient_lots() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "A1", "name": "A", "default_cost": "1.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();

    // Two inbound layers with a different cost.
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 2, "unit_cost": "1.00"}),
    )
    .await;
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 1, "unit_cost": "3.00"}),
    )
    .await;
    // More than the layers hold: refused, nothing changes.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "sale", "stock_item_id": item_id, "warehouse_id": wh, "quantity": -4}),
    )
    .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(
        reply.json["error"],
        "Insufficient stock lots to cover this movement (lots/FIFO)"
    );
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_on_hand"], json!(3));
    // A negative adjustment may drive a layer below zero, and the level stops at zero.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "adjustment", "stock_item_id": item_id, "warehouse_id": wh, "quantity": -5}),
    )
    .await;
    let adjusted = ok_json(reply, 201).await;
    assert_eq!(adjusted["updated_stock"]["quantity_on_hand"], json!(0));
    // Two adjustments: the first emptied the stock, the second had no layer left and made one negative.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "adjustment", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 2}),
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
}

#[tokio::test]
async fn a_rent_movement_lowers_stock_but_keeps_the_layer_value() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "R1", "name": "Rent", "default_cost": "5.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 4, "unit_cost": "5.00"}),
    )
    .await;
    let reply = move_stock(
        &admin,
        json!({"movement_type": "rent", "stock_item_id": item_id, "warehouse_id": wh, "quantity": -1}),
    )
    .await;
    let rented = ok_json(reply, 201).await;
    assert_eq!(rented["updated_stock"]["quantity_on_hand"], json!(3));
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(20));
}

#[tokio::test]
async fn return_and_waste_can_devalue_and_refusals_explain_why() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "D1", "name": "Devalued", "default_cost": "10.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 5, "unit_cost": "10.00"}),
    )
    .await;

    // A return of 2 with 30 percent off becomes a layer at 7.00.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "return", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 2, "devalue_enabled": true, "devalue_method": "percent", "devalue_percent": 30}),
    )
    .await;
    let returned = ok_json(reply, 201).await;
    assert_eq!(
        returned["message"],
        "Return movement recorded successfully with devaluation applied"
    );
    assert_eq!(returned["updated_stock"]["quantity_on_hand"], json!(7));
    assert_eq!(returned["movement"]["unit_cost"], json!(7));
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    // 5 at 10 = 50, 2 at 7 = 14 -> 64.
    assert_eq!(report["total_value"], json!(64));

    // Waste of 1 with a fixed cost 8.00: devalue then take from the devalued layer.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "waste", "stock_item_id": item_id, "warehouse_id": wh, "quantity": -1, "devalue_enabled": true, "devalue_method": "fixed", "devalue_unit_cost": "8.00"}),
    )
    .await;
    let wasted = ok_json(reply, 201).await;
    assert_eq!(
        wasted["message"],
        "Waste movement recorded successfully with devaluation applied"
    );
    assert_eq!(wasted["updated_stock"]["quantity_on_hand"], json!(6));
    // Devaluation moves 1 from the oldest 10.00 layer to 8.00, then the waste takes it:
    // 4 at 10 = 40 and 2 at 7 = 14 -> 54.
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(54));

    // Refusals.
    let reply = move_stock(
        &admin,
        json!({"movement_type": "return", "stock_item_id": item_id, "warehouse_id": wh, "quantity": -1}),
    )
    .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Return movements must use a positive quantity"
    );
    let reply = move_stock(
        &admin,
        json!({"movement_type": "waste", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 1}),
    )
    .await;
    assert_eq!(
        reply.json["error"],
        "Waste movements must use a negative quantity"
    );
    let reply = move_stock(
        &admin,
        json!({"movement_type": "return", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 1, "devalue_enabled": true, "devalue_method": "fixed", "devalue_unit_cost": "12.00"}),
    )
    .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Devaluation cost (12) cannot be greater than original cost (10)"
    );
    let reply = move_stock(
        &admin,
        json!({"movement_type": "return", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 1, "devalue_enabled": true, "devalue_method": "percent", "devalue_percent": 150}),
    )
    .await;
    assert_eq!(
        reply.json["error"],
        "Devaluation percent must be between 0 and 100"
    );
    // A non-trackable item cannot be devalued.
    let service = new_item(
        &admin,
        json!({"sku": "S1", "name": "Service", "is_trackable": false, "default_cost": "5.00"}),
    )
    .await;
    let reply = move_stock(
        &admin,
        json!({"movement_type": "devaluation", "stock_item_id": service["id"], "warehouse_id": wh, "quantity": 1, "devalue_method": "fixed", "devalue_unit_cost": "1.00"}),
    )
    .await;
    assert_eq!(
        reply.json["error"],
        "Stock item is not trackable. Devaluation requires trackable items."
    );
}

#[tokio::test]
async fn transfers_keep_one_reference_and_list_as_pairs() {
    let app = app().await;
    let admin = app.admin().await;
    let main = new_warehouse(&admin, "WH1", "Main").await;
    let store = new_warehouse(&admin, "WH2", "Store").await;
    let item = new_item(
        &admin,
        json!({"sku": "A1", "name": "A", "default_cost": "5.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": main, "quantity": 10, "unit_cost": "3.50"}),
    )
    .await;

    let reply = admin
        .post(
            TRANSFERS,
            json!({"stock_item_id": item_id, "from_warehouse_id": main, "to_warehouse_id": store, "quantity": "4", "notes": "move", "location": "B2"}),
        )
        .await;
    let made = ok_json(reply, 201).await;
    assert_eq!(made["message"], "Stock transfer completed successfully");
    let reference_id = made["reference_id"].as_i64().unwrap();
    assert_eq!(made["transfers"].as_array().unwrap().len(), 2);

    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    let rows = levels["stock_levels"].as_array().unwrap();
    let main_row = rows
        .iter()
        .find(|r| r["warehouse"]["id"] == json!(main))
        .unwrap();
    let store_row = rows
        .iter()
        .find(|r| r["warehouse"]["id"] == json!(store))
        .unwrap();
    assert_eq!(main_row["quantity_on_hand"], json!(6));
    assert_eq!(store_row["quantity_on_hand"], json!(4));
    assert_eq!(store_row["location"], "B2");

    // The transfer copied the cost 3.50: 10 units still value 35.00.
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(35));
    assert_eq!(report["item_details"].as_array().unwrap().len(), 2);

    let list = ok_json(admin.get(TRANSFERS).await, 200).await;
    assert_eq!(list["transfers"].as_array().unwrap().len(), 1);
    assert_eq!(list["pagination"]["total"], 1);
    let row = &list["transfers"][0];
    assert_eq!(row["reference_id"], reference_id);
    assert_eq!(row["quantity"], json!(4));
    assert_eq!(row["from_warehouse_code"], "WH1");
    assert_eq!(row["to_warehouse_code"], "WH2");
    assert_eq!(row["stock_item_sku"], "A1");

    let one = ok_json(admin.get(&format!("{TRANSFERS}/{reference_id}")).await, 200).await;
    assert_eq!(one["transfer"]["movements"].as_array().unwrap().len(), 2);
    assert_eq!(admin.get(&format!("{TRANSFERS}/999")).await.status, 404);

    // Too much stock in the source: refused.
    let reply = admin
        .post(
            TRANSFERS,
            json!({"stock_item_id": item_id, "from_warehouse_id": main, "to_warehouse_id": store, "quantity": 100}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(
        reply.json["error"],
        "Insufficient stock available in source warehouse"
    );
}

#[tokio::test]
async fn adjustments_record_a_reason_and_location() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(&admin, json!({"sku": "A1", "name": "A"})).await;
    let item_id = item["id"].as_i64().unwrap();
    let reply = admin
        .post(
            "/api/v1/inventory/adjustments",
            json!({"stock_item_id": item_id, "warehouse_id": wh, "quantity": 3, "location": "A3", "notes": "count"}),
        )
        .await;
    let made = ok_json(reply, 201).await;
    assert_eq!(made["message"], "Stock adjustment recorded successfully");
    assert_eq!(made["movement"]["reason"], "Stock adjustment");
    assert_eq!(made["movement"]["movement_type"], "adjustment");
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_on_hand"], json!(3));
    assert_eq!(levels["stock_levels"][0]["location"], "A3");

    // The list of movements filters by type and item.
    let list = ok_json(
        admin
            .get(&format!("{MOVEMENTS}?type=adjustment&item_id={item_id}"))
            .await,
        200,
    )
    .await;
    assert_eq!(list["total"], 1);
    let history = ok_json(
        admin
            .get(&format!(
                "/api/v1/inventory/reports/movement-history?item_id={item_id}"
            ))
            .await,
        200,
    )
    .await;
    assert_eq!(history["total_movements"], 1);
    assert_eq!(history["movements"][0]["type"], "adjustment");
}

#[tokio::test]
async fn reservations_hold_stock_expire_and_release() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(&admin, json!({"sku": "A1", "name": "A"})).await;
    let item_id = item["id"].as_i64().unwrap();
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 10}),
    )
    .await;
    let user_id = admin.user_id;

    // More than is available is refused by the rule.
    let too_much = app
        .app
        .write(move |tx| {
            twb_stock::reservations::create(
                tx,
                item_id,
                wh,
                dec("11"),
                "invoice",
                99,
                user_id,
                Some(2),
                None,
            )
        })
        .await;
    assert!(too_much.is_err());

    let first = app
        .app
        .write(move |tx| {
            twb_stock::reservations::create(
                tx,
                item_id,
                wh,
                dec("4"),
                "invoice",
                5,
                user_id,
                Some(2),
                Some("Invoice line 1".to_owned()),
            )
        })
        .await
        .expect("reservation");
    let first_id = first.id;
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_reserved"], json!(4));
    assert_eq!(levels["stock_levels"][0]["quantity_available"], json!(6));

    let item_after = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    assert_eq!(item_after["item"]["total_quantity_reserved"], json!(4));
    assert_eq!(item_after["item"]["total_quantity_available"], json!(6));
    let listed = ok_json(admin.get(RESERVATIONS).await, 200).await;
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["items"][0]["stock_item_sku"], "A1");
    assert_eq!(listed["items"][0]["warehouse_code"], "WH1");
    let one = ok_json(admin.get(&format!("{RESERVATIONS}/{first_id}")).await, 200).await;
    assert_eq!(one["reservation"]["status"], "reserved");
    assert_eq!(one["reservation"]["reservation_type"], "invoice");

    // Fulfil releases the hold and can only happen once.
    let reply = admin
        .post(&format!("{RESERVATIONS}/{first_id}/fulfill"), json!({}))
        .await;
    let fulfilled = ok_json(reply, 200).await;
    assert_eq!(fulfilled["reservation"]["status"], "fulfilled");
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_reserved"], json!(0));
    let reply = admin
        .post(&format!("{RESERVATIONS}/{first_id}/fulfill"), json!({}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Reservation cannot be fulfilled in its current state"
    );

    // A second one is cancelled.
    let second = app
        .app
        .write(move |tx| {
            twb_stock::reservations::create(
                tx,
                item_id,
                wh,
                dec("2"),
                "quote",
                7,
                user_id,
                Some(30),
                None,
            )
        })
        .await
        .expect("reservation");
    let reply = admin
        .post(&format!("{RESERVATIONS}/{}/cancel", second.id), json!({}))
        .await;
    let cancelled = ok_json(reply, 200).await;
    assert_eq!(cancelled["reservation"]["status"], "cancelled");

    // One that passes its date expires when the list is read, and by the clock job.
    let third = app
        .app
        .write(move |tx| {
            twb_stock::reservations::create(
                tx,
                item_id,
                wh,
                dec("3"),
                "quote",
                8,
                user_id,
                Some(1),
                None,
            )
        })
        .await
        .expect("reservation");
    app.set_now("2026-03-07T10:00:00Z");
    let listed = ok_json(admin.get(RESERVATIONS).await, 200).await;
    assert_eq!(listed["total"], 0);
    let all = ok_json(admin.get(&format!("{RESERVATIONS}?status=all")).await, 200).await;
    let expired = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(third.id))
        .unwrap();
    assert_eq!(expired["status"], "expired");
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_reserved"], json!(0));

    let fourth = app
        .app
        .write(move |tx| {
            twb_stock::reservations::create(
                tx,
                item_id,
                wh,
                dec("1"),
                "quote",
                9,
                user_id,
                Some(1),
                None,
            )
        })
        .await
        .expect("reservation");
    app.set_now("2026-03-09T10:00:00Z");
    app.run_job("expire_stock_reservations").await;
    let one = ok_json(
        admin.get(&format!("{RESERVATIONS}/{}", fourth.id)).await,
        200,
    )
    .await;
    assert_eq!(one["reservation"]["status"], "expired");
}

#[tokio::test]
async fn purchase_orders_are_numbered_totalled_sent_received_and_cancelled() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app).await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let supplier = new_supplier(&admin, "SUP-1", "Parts Ltd").await;
    let item = new_item(
        &admin,
        json!({"sku": "PART", "name": "Part", "default_cost": "9.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();

    let reply = admin
        .post(
            ORDERS,
            json!({
                "supplier_id": supplier,
                "project_id": 1,
                "order_date": "2026-03-04",
                "expected_delivery_date": "2026-03-10",
                "currency_code": "EUR",
                "notes": "to supplier",
                "internal_notes": "internal",
                "items": [
                    {"description": "Part", "stock_item_id": item_id, "quantity_ordered": 2, "unit_cost": "10.50", "warehouse_id": wh},
                    {"description": "Labour", "quantity_ordered": 3, "unit_cost": "4.25"}
                ]
            }),
        )
        .await;
    let made = ok_json(reply, 201).await;
    let order = &made["purchase_order"];
    assert_eq!(order["po_number"], "PO-20260304-0001");
    assert_eq!(order["status"], "draft");
    assert_eq!(order["subtotal"], json!(33.75));
    assert_eq!(order["total_amount"], json!(33.75));
    assert_eq!(order["supplier_name"], "Parts Ltd");
    assert_eq!(order["supplier_code"], "SUP-1");
    assert_eq!(order["internal_notes"], "internal");
    assert_eq!(order["items"].as_array().unwrap().len(), 2);
    assert_eq!(order["items"][0]["line_total"], json!(21));
    let order_id = order["id"].as_i64().unwrap();

    // Update while draft: replace the items.
    let reply = admin
        .put(
            &format!("{ORDERS}/{order_id}"),
            json!({"notes": "changed", "items": [{"description": "Part", "stock_item_id": item_id, "quantity_ordered": 5, "unit_cost": "10.00", "warehouse_id": wh}]}),
        )
        .await;
    let updated = ok_json(reply, 200).await["purchase_order"].clone();
    assert_eq!(updated["subtotal"], json!(50));
    assert_eq!(updated["notes"], "changed");
    assert_eq!(updated["internal_notes"], "internal");

    // Send, then no more changes.
    let reply = admin
        .post(&format!("{ORDERS}/{order_id}/send"), json!({}))
        .await;
    let sent = ok_json(reply, 200).await;
    assert_eq!(sent["purchase_order"]["status"], "sent");
    let reply = admin
        .put(&format!("{ORDERS}/{order_id}"), json!({"notes": "late"}))
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply.json["error"]
            .as_str()
            .unwrap()
            .contains("Only draft orders can be updated")
    );
    assert_eq!(
        admin.delete(&format!("{ORDERS}/{order_id}")).await.status,
        400
    );

    // Receive 4 of 5 into the warehouse: stock rises, project cost posted.
    let reply = admin
        .post(
            &format!("{ORDERS}/{order_id}/receive"),
            json!({"warehouse_id": wh, "received_date": "2026-03-05", "items": [{"item_id": updated["items"][0]["id"], "quantity_received": 4}]}),
        )
        .await;
    let received = ok_json(reply, 200).await;
    assert_eq!(received["purchase_order"]["status"], "received");
    assert_eq!(received["purchase_order"]["received_date"], "2026-03-05");
    assert_eq!(
        received["purchase_order"]["items"][0]["quantity_received"],
        json!(4)
    );
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_on_hand"], json!(4));
    let movements = ok_json(
        admin
            .get(&format!("{MOVEMENTS}?movement_type=purchase"))
            .await,
        200,
    )
    .await;
    assert_eq!(movements["total"], 1);
    assert_eq!(movements["items"][0]["quantity"], json!(4));
    assert_eq!(movements["items"][0]["reference_type"], "purchase_order");
    assert_eq!(movements["items"][0]["reference_id"], json!(order_id));
    assert_eq!(movements["items"][0]["unit_cost"], json!(10));
    let costs = app
        .read(|r| {
            let mut q = r.prepare("SELECT description, amount, category, billable, cost_date, currency_code FROM project_costs")?;
            let rows = q.query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, Dec4>(1)?,
                    x.get::<_, String>(2)?,
                    x.get::<_, bool>(3)?,
                    x.get::<_, String>(4)?,
                    x.get::<_, String>(5)?,
                ))
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(costs.len(), 1);
    assert_eq!(costs[0].0, "Purchase Order PO-20260304-0001");
    assert_eq!(costs[0].1, dec("40"));
    assert_eq!(costs[0].2, "material");
    assert!(costs[0].3);
    assert_eq!(costs[0].4, "2026-03-05");
    assert_eq!(costs[0].5, "EUR");

    // Receiving again changes nothing more.
    let reply = admin
        .post(
            &format!("{ORDERS}/{order_id}/receive"),
            json!({"warehouse_id": wh}),
        )
        .await;
    assert_eq!(reply.status, 200);
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_on_hand"], json!(4));
    let reply = admin
        .post(&format!("{ORDERS}/{order_id}/cancel"), json!({}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Cannot cancel purchase order with status 'received'"
    );

    // A draft can be deleted; a second one can be cancelled.
    let other = ok_json(
        admin
            .post(ORDERS, json!({"supplier_id": supplier, "items": [{"description": "X", "quantity_ordered": 1, "unit_cost": 1}]}))
            .await,
        201,
    )
    .await;
    let other_id = other["purchase_order"]["id"].as_i64().unwrap();
    assert_eq!(other["purchase_order"]["po_number"], "PO-20260304-0002");
    let reply = admin.delete(&format!("{ORDERS}/{other_id}")).await;
    assert_eq!(reply.json["message"], "Purchase order deleted successfully");
    let third = ok_json(
        admin
            .post(ORDERS, json!({"supplier_id": supplier, "items": [{"description": "Y", "quantity_ordered": 1, "unit_cost": 1}]}))
            .await,
        201,
    )
    .await;
    let third_id = third["purchase_order"]["id"].as_i64().unwrap();
    let reply = admin
        .post(&format!("{ORDERS}/{third_id}/cancel"), json!({}))
        .await;
    assert_eq!(reply.json["purchase_order"]["status"], "cancelled");

    // The list filters by status and supplier, and exports as CSV.
    let list = ok_json(
        admin
            .get(&format!("{ORDERS}?status=received&supplier_id={supplier}"))
            .await,
        200,
    )
    .await;
    assert_eq!(list["total"], 1);
    assert_eq!(list["pagination"]["total"], 1);
    let csv = admin.get(&format!("{ORDERS}/export.csv")).await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    assert!(text.contains("po_number,supplier_code,supplier_name"));
    assert!(text.contains("PO-20260304-0001"));
}

#[tokio::test]
async fn purchase_order_pdf_and_email_go_out_with_the_attachment() {
    let app = app().await;
    let admin = app.admin().await;
    let supplier = ok_json(
        admin
            .post(
                SUPPLIERS,
                json!({"code": "SUP-1", "name": "Parts Ltd", "email": "orders@example.test"}),
            )
            .await,
        201,
    )
    .await;
    let supplier_id = supplier["supplier"]["id"].as_i64().unwrap();
    let order = ok_json(
        admin
            .post(ORDERS, json!({"supplier_id": supplier_id, "items": [{"description": "Part", "quantity_ordered": 2, "unit_cost": "5.00"}]}))
            .await,
        201,
    )
    .await;
    let order_id = order["purchase_order"]["id"].as_i64().unwrap();

    let pdf = admin.get(&format!("{ORDERS}/{order_id}/pdf")).await;
    assert_eq!(pdf.status, 200);
    assert!(pdf.body.starts_with(b"%PDF-"), "not a PDF");
    assert!(
        pdf.headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("PO-")
    );

    let reply = admin
        .post(&format!("{ORDERS}/{order_id}/email"), json!({}))
        .await;
    let sent = ok_json(reply, 200).await;
    assert_eq!(sent["recipient"], "orders@example.test");
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(
        mails[0].subject,
        format!(
            "Purchase Order {}",
            order["purchase_order"]["po_number"].as_str().unwrap()
        )
    );
    assert_eq!(mails[0].attachments.len(), 1);
    assert!(mails[0].attachments[0].bytes.starts_with(b"%PDF-"));

    // An order without a supplier email can still be sent to a given address.
    let other = new_supplier(&admin, "SUP-2", "No Mail").await;
    let order2 = ok_json(
        admin
            .post(ORDERS, json!({"supplier_id": other, "items": [{"description": "Z", "quantity_ordered": 1, "unit_cost": 1}]}))
            .await,
        201,
    )
    .await;
    let order2_id = order2["purchase_order"]["id"].as_i64().unwrap();
    let reply = admin
        .post(&format!("{ORDERS}/{order2_id}/email"), json!({}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Supplier has no email address; provide recipient in the request body"
    );
    let reply = admin
        .post(
            &format!("{ORDERS}/{order2_id}/email"),
            json!({"recipient": "buyer@example.test"}),
        )
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(app.mails().await.len(), 2);
}

#[tokio::test]
async fn reports_value_stock_and_count_it_by_hand() {
    let app = app().await;
    let admin = app.admin().await;
    let wh1 = new_warehouse(&admin, "WH1", "Main").await;
    let wh2 = new_warehouse(&admin, "WH2", "Store").await;
    let pen = new_item(
        &admin,
        json!({"sku": "PEN", "name": "Pen", "category": "Office", "default_cost": "4.00", "reorder_point": "5", "reorder_quantity": "10"}),
    )
    .await;
    let pen_id = pen["id"].as_i64().unwrap();
    let book = new_item(
        &admin,
        json!({"sku": "BOOK", "name": "Book", "category": "Office", "default_cost": "9.00", "currency_code": "USD"}),
    )
    .await;
    let book_id = book["id"].as_i64().unwrap();
    // Pen: 2 in WH1 (below the reorder point 5), 10 in WH2. Book: 3 in WH1.
    for (item_id, wh, qty, cost) in [
        (pen_id, wh1, 2, "4.00"),
        (pen_id, wh2, 10, "4.00"),
        (book_id, wh1, 3, "9.00"),
    ] {
        let reply = move_stock(
            &admin,
            json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": qty, "unit_cost": cost}),
        )
        .await;
        assert_eq!(reply.status, 201, "{}", reply.json);
    }
    // Sell 2 pens from WH2.
    move_stock(
        &admin,
        json!({"movement_type": "sale", "stock_item_id": pen_id, "warehouse_id": wh2, "quantity": -2}),
    )
    .await;

    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(8 + 32 + 27));
    let by_wh = &report["by_warehouse"];
    assert_eq!(by_wh["Main (WH1)"]["value"], json!(8 + 27));
    assert_eq!(by_wh["Store (WH2)"]["value"], json!(32));
    assert_eq!(report["by_category"]["Office"]["value"], json!(67));

    let filtered = ok_json(
        admin
            .get(&format!("/api/v1/inventory/reports/valuation?warehouse_id={wh1}&category=Office&currency_code=EUR"))
            .await,
        200,
    )
    .await;
    assert_eq!(filtered["total_value"], json!(8));
    assert_eq!(filtered["item_details"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["warehouse_id"], json!(wh1));
    assert_eq!(filtered["category"], "Office");

    // The dashboard: 2 items, 2 warehouses, 67 value, 1 low-stock item.
    let board = ok_json(admin.get("/api/v1/inventory/reports/dashboard").await, 200).await;
    assert_eq!(board["total_items"], json!(2));
    assert_eq!(board["total_warehouses"], json!(2));
    assert_eq!(board["total_value"], json!(67));
    assert_eq!(board["low_stock_count"], json!(1));
    assert_eq!(board["currency"], "EUR");

    // Low stock: the pen in WH1 needs 3 more.
    let low = ok_json(admin.get("/api/v1/inventory/reports/low-stock").await, 200).await;
    assert_eq!(low["items"].as_array().unwrap().len(), 1);
    assert_eq!(low["items"][0]["item_sku"], "PEN");
    assert_eq!(low["items"][0]["warehouse_code"], "WH1");
    assert_eq!(low["items"][0]["shortfall"], json!(3));
    assert_eq!(low["items"][0]["reorder_quantity"], json!(10));
    let low = ok_json(
        admin
            .get(&format!(
                "/api/v1/inventory/reports/low-stock?warehouse_id={wh2}"
            ))
            .await,
        200,
    )
    .await;
    assert_eq!(low["items"].as_array().unwrap().len(), 0);

    // Turnover of the sold pen: 2 sold, average stock 8 (first row 2? first warehouse_stock row is WH1 = 2).
    let turnover = ok_json(
        admin
            .get("/api/v1/inventory/reports/turnover?start_date=2026-03-01&end_date=2026-03-31")
            .await,
        200,
    )
    .await;
    assert_eq!(turnover["items"].as_array().unwrap().len(), 1);
    assert_eq!(turnover["items"][0]["sku"], "PEN");
    assert_eq!(turnover["items"][0]["quantity_sold"], json!(2));
    assert_eq!(turnover["items"][0]["avg_stock"], json!(2));
    assert_eq!(turnover["items"][0]["turnover_rate"], json!(1));

    // Movement history paged.
    let history = ok_json(
        admin
            .get("/api/v1/inventory/reports/movement-history?page=1&per_page=2")
            .await,
        200,
    )
    .await;
    assert_eq!(history["movements"].as_array().unwrap().len(), 2);
    assert_eq!(history["total_movements"], json!(4));
    assert_eq!(history["pagination"]["total"], json!(4));

    // Stock-level CSV has the fields of the old export.
    let csv = admin
        .get("/api/v1/inventory/stock-levels/export.csv?low_stock=true")
        .await;
    let text = csv.text();
    assert!(text.contains("warehouse_code,warehouse_name,sku,item_name,quantity_on_hand,quantity_reserved,quantity_available,location,category"));
    assert!(text.contains("WH1,Main,PEN,Pen,2,0,2,,Office"));
}

#[tokio::test]
async fn settings_choose_reservation_and_adjustment_rules() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "A1", "name": "A", "default_cost": "2.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 10}),
    )
    .await;

    // Only the office settings permission sees the inventory settings page.
    let clerk = app
        .with_permissions(&["view_inventory", "manage_stock_movements"])
        .await;
    assert_eq!(
        clerk
            .get("/api/v1/settings/inventory_settings")
            .await
            .status,
        403
    );
    let values = ok_json(admin.get("/api/v1/settings/inventory_settings").await, 200).await;
    assert_eq!(values["inventory_auto_reserve_on_invoice"], false);
    assert_eq!(values["inventory_reduce_on_invoice_sent"], true);
    assert_eq!(values["inventory_reduce_on_invoice_paid"], false);
    assert_eq!(values["inventory_quote_reservation_expiry_days"], 30);
    let reply = admin
        .put(
            "/api/v1/settings/inventory_settings",
            json!({"inventory_require_approval_for_adjustments": true, "inventory_quote_reservation_expiry_days": 7}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let values = ok_json(admin.get("/api/v1/settings/inventory_settings").await, 200).await;
    assert_eq!(values["inventory_require_approval_for_adjustments"], true);
    assert_eq!(values["inventory_quote_reservation_expiry_days"], 7);

    // With approval required, a clerk may not adjust stock without the approval permission.
    let reply = clerk
        .post(
            "/api/v1/inventory/adjustments",
            json!({"stock_item_id": item_id, "warehouse_id": wh, "quantity": 1, "reason": "count"}),
        )
        .await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    assert_eq!(
        reply.json["error"],
        "You do not have permission to approve stock adjustments."
    );
    let approver = app
        .with_permissions(&[
            "view_inventory",
            "manage_stock_movements",
            "approve_stock_adjustments",
        ])
        .await;
    let reply = approver
        .post(
            "/api/v1/inventory/adjustments",
            json!({"stock_item_id": item_id, "warehouse_id": wh, "quantity": 1, "reason": "count"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);

    // The helper of the rule says the same.
    let approver_id = approver.user_id;
    let can = app
        .read(move |r| {
            let user = twb_core::User::load(r, approver_id)?.expect("user");
            Ok(twb_stock::reservations::user_can_approve_stock_adjustments(
                &user,
            ))
        })
        .await;
    assert!(can);

    // Personal menu switch.
    let mine = ok_json(admin.get("/api/v1/settings/inventory").await, 200).await;
    assert_eq!(mine["ui_show_inventory"], true);
    let reply = admin
        .put(
            "/api/v1/settings/inventory",
            json!({"ui_show_inventory": false}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mine = ok_json(admin.get("/api/v1/settings/inventory").await, 200).await;
    assert_eq!(mine["ui_show_inventory"], false);
}

#[tokio::test]
async fn reservation_helpers_for_quotes_and_invoices() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app).await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "PEN", "name": "Pen", "default_cost": "2.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 10, "unit_cost": "2.00"}),
    )
    .await;
    let created_by = admin.user_id;

    // A quote with one stock line.
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO quotes (id, quote_number, client_id, title, created_by, created_at, updated_at)
             VALUES (1, 'Q-1', 1, 'Quote', ?1, '2026-03-01T00:00:00Z', '2026-03-01T00:00:00Z')",
            params![created_by],
        )?;
        tx.execute(
            "INSERT INTO quote_items (quote_id, description, quantity, unit_price, total_amount, stock_item_id, warehouse_id, is_stock_item, created_at)
             VALUES (1, 'Pen', 30000, 50000, 150000, ?1, ?2, 1, '2026-03-01T00:00:00Z')",
            params![item_id, wh],
        )?;
        Ok(())
    })
    .await;

    // Not turned on: sending reserves nothing.
    app.write(move |tx| twb_stock::reservations::reserve_quote_on_send(tx, 1, created_by))
        .await;
    let left = app
        .read(move |r| twb_stock::reservations::stock_left(r, Some(item_id), Some(wh)))
        .await;
    assert_eq!(left, Some(dec("10")));

    // Turned on: sending reserves the 3 on the quote.
    let reply = admin
        .put(
            "/api/v1/settings/inventory_settings",
            json!({"inventory_auto_reserve_on_quote_sent": true, "inventory_quote_reservation_expiry_days": 5}),
        )
        .await;
    assert_eq!(reply.status, 200);
    let warnings = app
        .write(move |tx| twb_stock::reservations::reserve_quote_on_send(tx, 1, created_by))
        .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let left = app
        .read(move |r| twb_stock::reservations::stock_left(r, Some(item_id), Some(wh)))
        .await;
    assert_eq!(left, Some(dec("7")));

    // Accepting again does not add a second hold.
    app.write(move |tx| twb_stock::reservations::reserve_quote_on_accept(tx, 1, created_by))
        .await;
    let left = app
        .read(move |r| twb_stock::reservations::stock_left(r, Some(item_id), Some(wh)))
        .await;
    assert_eq!(left, Some(dec("7")));

    // Rejecting the quote releases it.
    let cancelled = app
        .app
        .write(move |tx| twb_stock::reservations::cancel_quote_reservations(tx, 1))
        .await
        .expect("cancel quotes");
    assert_eq!(cancelled, 1);
    let left = app
        .read(move |r| twb_stock::reservations::stock_left(r, Some(item_id), Some(wh)))
        .await;
    assert_eq!(left, Some(dec("10")));

    // Turn on auto reserve for invoices.
    let reply = admin
        .put(
            "/api/v1/settings/inventory_settings",
            json!({"inventory_auto_reserve_on_invoice": true}),
        )
        .await;
    assert_eq!(reply.status, 200);
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO invoices (id, invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES (1, 'INV-1', 'Acme', 1, '2026-03-04', '2026-04-03', 'draft', ?1, '2026-03-04T00:00:00Z', '2026-03-04T00:00:00Z')",
            params![created_by],
        )?;
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, stock_item_id, warehouse_id, is_stock_item, created_at)
             VALUES (1, 'Pen', 40000, 50000, 200000, ?1, ?2, 1, '2026-03-04T00:00:00Z')",
            params![item_id, wh],
        )?;
        tx.execute(
            "INSERT INTO extra_goods (id, invoice_id, name, category, quantity, unit_price, total_amount, currency_code, billable, stock_item_id, created_by, created_at, updated_at)
             VALUES (1, 1, 'Gift pen', 'product', 10000, 0, 0, 'EUR', 1, ?1, ?2, '2026-03-04T00:00:00Z', '2026-03-04T00:00:00Z')",
            params![item_id, created_by],
        )?;
        Ok(())
    })
    .await;

    // Reservations are made for the stock lines.
    let warnings = app
        .app
        .write(move |tx| {
            twb_stock::reservations::ensure_invoice_reservations(tx, 1, Some(created_by))
        })
        .await
        .expect("ensure");
    assert!(warnings.is_empty(), "{warnings:?}");
    let left = app
        .read(move |r| twb_stock::reservations::stock_left(r, Some(item_id), Some(wh)))
        .await;
    assert_eq!(left, Some(dec("6")));
    // Running it again changes nothing.
    app.write(move |tx| {
        twb_stock::reservations::ensure_invoice_reservations(tx, 1, Some(created_by))
    })
    .await;
    let left = app
        .read(move |r| twb_stock::reservations::stock_left(r, Some(item_id), Some(wh)))
        .await;
    assert_eq!(left, Some(dec("6")));

    // Sending the bill reduces the stock: 4 for the line and 1 for the extra good.
    let warnings = app
        .app
        .write(move |tx| twb_stock::reservations::reduce_for_invoice(tx, 1, Some(created_by)))
        .await
        .expect("reduce");
    assert!(warnings.is_empty(), "{warnings:?}");
    let left = app
        .read(move |r| twb_stock::reservations::stock_left(r, Some(item_id), Some(wh)))
        .await;
    assert_eq!(left, Some(dec("5")));
    let levels = ok_json(admin.get("/api/v1/inventory/stock-levels").await, 200).await;
    assert_eq!(levels["stock_levels"][0]["quantity_on_hand"], json!(5));
    assert_eq!(levels["stock_levels"][0]["quantity_reserved"], json!(0));
    let movements = ok_json(
        admin
            .get(&format!("{MOVEMENTS}?reference_type=invoice"))
            .await,
        200,
    )
    .await;
    assert_eq!(movements["total"], 1);
    let goods = ok_json(
        admin
            .get(&format!("{MOVEMENTS}?reference_type=invoice_extra_good"))
            .await,
        200,
    )
    .await;
    assert_eq!(goods["total"], 1);
    assert_eq!(goods["items"][0]["quantity"], json!(-1));
    // A line with no stock item or warehouse has no value for stock left.
    let none = app
        .read(move |r| twb_stock::reservations::stock_left(r, None, Some(wh)))
        .await;
    assert_eq!(none, None);
}

#[tokio::test]
async fn api_keys_need_the_inventory_scope_and_the_module_must_be_on() {
    let app = app().await;
    let admin = app.admin().await;
    let read_key = app.api_key(&admin, &["read:inventory"]).await;
    assert_eq!(read_key.get(ITEMS).await.status, 200);
    let reply = read_key
        .post(ITEMS, json!({"sku": "K1", "name": "Key"}))
        .await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    let write_key = app.api_key(&admin, &["write:inventory"]).await;
    let reply = write_key
        .post(ITEMS, json!({"sku": "K1", "name": "Key"}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(app.anonymous().get(ITEMS).await.status, 401);

    // With the inventory module switched off, the doors are closed.
    app.write(|tx| tx.set_setting("disabled_module_ids", "[\"inventory\"]"))
        .await;
    let reply = admin.get(ITEMS).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    assert_eq!(reply.json["code"], "module_disabled");
}

#[tokio::test]
async fn a_legacy_lot_is_seeded_when_stock_has_no_layers() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "OLD", "name": "Old", "default_cost": "2.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    // Stock that came from before the lots existed.
    app.write(move |tx| {
        twb_stock::warehouses::ensure_row(tx, wh, item_id)?;
        tx.execute(
            "UPDATE warehouse_stock SET quantity_on_hand = 50000 WHERE warehouse_id = ?1 AND stock_item_id = ?2",
            params![wh, item_id],
        )?;
        Ok(())
    })
    .await;
    let reply = move_stock(
        &admin,
        json!({"movement_type": "sale", "stock_item_id": item_id, "warehouse_id": wh, "quantity": -2}),
    )
    .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let report = ok_json(admin.get("/api/v1/inventory/reports/valuation").await, 200).await;
    assert_eq!(report["total_value"], json!(6));
    let detail = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    assert_eq!(detail["lots"][0]["lots"][0]["quantity"], json!(3));
    assert_eq!(detail["lots"][0]["lots"][0]["unit_cost"], json!(2));
}

#[tokio::test]
async fn every_change_is_logged_and_announced() {
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(&admin, json!({"sku": "A1", "name": "A"})).await;
    let item_id = item["id"].as_i64().unwrap();
    let reply = move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item_id, "warehouse_id": wh, "quantity": 1}),
    )
    .await;
    assert_eq!(reply.status, 201);
    let events = app.events().await;
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"warehouse.created"), "{names:?}");
    assert!(names.contains(&"stock_item.created"), "{names:?}");
    assert!(names.contains(&"stock_movement.created"), "{names:?}");
    let logged = app
        .read(|r| {
            let count: i64 = r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type IN ('stock_item', 'warehouse', 'stock_movement')",
                [],
                |x| x.get(0),
            )?;
            Ok(count)
        })
        .await;
    assert!(logged >= 3);
}

#[tokio::test]
async fn an_unknown_error_is_never_swallowed() {
    // A bad item on a movement is a clear 400 or 404, never a silent success.
    let app = app().await;
    let admin = app.admin().await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let reply = move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": 999, "warehouse_id": wh, "quantity": 1}),
    )
    .await;
    assert_eq!(reply.status, 404, "{}", reply.json);
    assert_eq!(reply.json["error"], "Stock item not found");
    let item = new_item(&admin, json!({"sku": "A1", "name": "A"})).await;
    let reply = move_stock(
        &admin,
        json!({"movement_type": "purchase", "stock_item_id": item["id"], "warehouse_id": 999, "quantity": 1}),
    )
    .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "Warehouse not found");
}

#[tokio::test]
async fn a_refused_stock_reduction_leaves_stock_movements_and_lots_untouched() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app).await;
    let item = new_item(
        &admin,
        json!({"sku": "PEN-1", "name": "Pen", "default_cost": "4.00", "is_trackable": true}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    // A second item with no stock at all, for an extra good.
    let gift = new_item(
        &admin,
        json!({"sku": "GIFT-1", "name": "Gift", "default_cost": "1.00", "is_trackable": true}),
    )
    .await;
    let gift_id = gift["id"].as_i64().unwrap();
    let wh = new_warehouse(&admin, "MAIN", "Main").await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved, created_at, updated_at)
             VALUES (?1, ?2, 20000, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![wh, item_id],
        )?;
        tx.execute(
            "INSERT INTO stock_lots (stock_item_id, warehouse_id, lot_type, unit_cost, quantity_on_hand, created_at, created_by)
             VALUES (?1, ?2, 'normal', 40000, 20000, '2026-01-01T00:00:00Z', ?3)",
            params![item_id, wh, admin_id],
        )?;
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved, created_at, updated_at)
             VALUES (?1, ?2, 10000, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![wh, gift_id],
        )?;
        tx.execute(
            "INSERT INTO stock_lots (stock_item_id, warehouse_id, lot_type, unit_cost, quantity_on_hand, created_at, created_by)
             VALUES (?1, ?2, 'normal', 10000, 10000, '2026-01-01T00:00:00Z', ?3)",
            params![gift_id, wh, admin_id],
        )?;
        tx.execute(
            "INSERT INTO invoices (id, invoice_number, client_name, client_id, issue_date, due_date, status,
               subtotal, tax_rate, tax_amount, total_amount, currency_code, amount_paid, created_by, created_at, updated_at)
             VALUES (1, 'INV-1', 'Acme', 1, '2026-03-01', '2026-03-31', 'draft', 5000000, 0, 0, 5000000, 'EUR', 0, ?1,
               '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![admin_id],
        )?;
        // Five pens on the line, more than the two in stock.
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind,
               stock_item_id, warehouse_id, is_stock_item, created_at)
             VALUES (1, 'Pen', 50000, 1000000, 5000000, 'manual', ?1, ?2, 1, '2026-01-01T00:00:00Z')",
            params![item_id, wh],
        )?;
        // One extra good that is also short: two asked, one in stock.
        tx.execute(
            "INSERT INTO extra_goods (id, invoice_id, name, category, quantity, unit_price, total_amount, currency_code,
               billable, stock_item_id, created_by, created_at, updated_at)
             VALUES (1, 1, 'Gift', 'product', 20000, 0, 0, 'EUR', 1, ?1, ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![gift_id, admin_id],
        )?;
        Ok(())
    })
    .await;
    let warnings = app
        .write(move |tx| twb_stock::reservations::reduce_for_invoice(tx, 1, Some(admin_id)))
        .await;
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("Pen"), "{warnings:?}");
    assert!(warnings[1].contains("Gift"), "{warnings:?}");
    let (on_hand, movements, lots, allocations): (i64, i64, i64, i64) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT quantity_on_hand FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
                    params![wh, item_id],
                    |x| x.get(0),
                )?,
                r.query_row("SELECT count(*) FROM stock_movements", [], |x| x.get(0))?,
                r.query_row(
                    "SELECT coalesce(sum(quantity_on_hand), 0) FROM stock_lots WHERE stock_item_id = ?1",
                    [item_id],
                    |x| x.get(0),
                )?,
                r.query_row("SELECT count(*) FROM stock_lot_allocations", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!(
        (on_hand, movements, lots, allocations),
        (20000, 0, 20000, 0),
        "a refused reduction leaves stock, lots and movements untouched"
    );
}

#[tokio::test]
async fn a_refused_reservation_change_keeps_the_old_reservation() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app).await;
    let wh = new_warehouse(&admin, "WH1", "Main").await;
    let item = new_item(
        &admin,
        json!({"sku": "PEN", "name": "Pen", "default_cost": "2.00"}),
    )
    .await;
    let item_id = item["id"].as_i64().unwrap();
    let admin_id = admin.user_id;
    let reply = admin
        .put(
            "/api/v1/settings/inventory_settings",
            json!({"inventory_auto_reserve_on_invoice": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    app.write(move |tx| {
        twb_stock::warehouses::ensure_row(tx, wh, item_id)?;
        tx.execute(
            "UPDATE warehouse_stock SET quantity_on_hand = 20000 WHERE warehouse_id = ?1 AND stock_item_id = ?2",
            params![wh, item_id],
        )?;
        tx.execute(
            "INSERT INTO invoices (id, invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES (1, 'INV-1', 'Acme', 1, '2026-03-04', '2026-04-03', 'draft', ?1, '2026-03-04T00:00:00Z', '2026-03-04T00:00:00Z')",
            params![admin_id],
        )?;
        tx.execute(
            "INSERT INTO invoice_items (id, invoice_id, description, quantity, unit_price, total_amount, stock_item_id, warehouse_id, is_stock_item, created_at)
             VALUES (1, 1, 'Pen', 20000, 50000, 100000, ?1, ?2, 1, '2026-03-04T00:00:00Z')",
            params![item_id, wh],
        )?;
        Ok(())
    })
    .await;
    let warnings = app
        .write(move |tx| {
            twb_stock::reservations::ensure_invoice_reservations(tx, 1, Some(admin_id))
        })
        .await;
    assert!(warnings.is_empty(), "{warnings:?}");

    // The line asks for five pens; there are only two. Nothing moves: the old hold stays.
    let warnings = app
        .write(move |tx| {
            twb_stock::reservations::sync_invoice_line_reservation(
                tx,
                1,
                1,
                "Pen",
                Some(item_id),
                Some(wh),
                dec("5"),
                Some(item_id),
                Some(wh),
                Some(admin_id),
            )
        })
        .await;
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let (reserved, status): (i64, String) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT quantity_reserved FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
                    params![wh, item_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT status FROM stock_reservations WHERE stock_item_id = ?1 AND warehouse_id = ?2",
                    params![item_id, wh],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(
        (reserved, status.as_str()),
        (20000, "reserved"),
        "a refused change keeps the old reservation and its hold"
    );

    // A reservation for stock that does not exist leaves no empty stock row behind.
    let other = new_item(&admin, json!({"sku": "ZERO", "name": "Zero"})).await;
    let zero_id = other["id"].as_i64().unwrap();
    let failed: bool = app
        .write(move |tx| {
            let result = twb_stock::reservations::create(
                tx,
                zero_id,
                wh,
                dec("1"),
                "quote",
                1,
                admin_id,
                Some(30),
                None,
            );
            Ok(result.is_err())
        })
        .await;
    assert!(failed);
    let rows: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
                params![wh, zero_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(rows, 0, "a refused reservation leaves no stock row");
}

#[tokio::test]
async fn editing_a_purchase_order_without_see_costs_keeps_the_unit_costs() {
    let app = app().await;
    let admin = app.admin().await;
    let buyer = app
        .with_permissions(&[
            "view_inventory",
            "manage_purchase_orders",
            "view_stock_history",
        ])
        .await;
    let supplier = new_supplier(&admin, "SUP1", "Supplier One").await;
    let made = admin
        .post(
            ORDERS,
            json!({
                "supplier_id": supplier,
                "order_date": "2026-03-04",
                "currency_code": "EUR",
                "items": [
                    {"description": "Paper", "quantity_ordered": "10", "unit_cost": "7.50"},
                    {"description": "Ink", "quantity_ordered": "2", "unit_cost": "3.25"}
                ]
            }),
        )
        .await;
    let order = ok_json(made, 201).await["purchase_order"].clone();
    let order_id = order["id"].as_i64().unwrap();
    let paper_id = order["items"][0]["id"].as_i64().unwrap();
    let ink_id = order["items"][1]["id"].as_i64().unwrap();
    let seen =
        ok_json(buyer.get(&format!("{ORDERS}/{order_id}")).await, 200).await["purchase_order"]
            .clone();
    assert_eq!(seen["items"][0]["unit_cost"], Value::Null);
    // Reordered, one line removed and one added; costs come back as "0" or null.
    let body = json!({
        "order_date": "2026-03-04",
        "expected_delivery_date": null,
        "project_id": null,
        "currency_code": "EUR",
        "notes": null,
        "internal_notes": null,
        "items": [
            {"id": ink_id, "description": "Ink", "quantity_ordered": "2", "unit_cost": "0"},
            {"id": paper_id, "description": "Paper", "quantity_ordered": "10", "unit_cost": null},
            {"description": "Pen", "quantity_ordered": "1", "unit_cost": "2.50"}
        ]
    });
    let saved = buyer.put(&format!("{ORDERS}/{order_id}"), body).await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let after =
        ok_json(admin.get(&format!("{ORDERS}/{order_id}")).await, 200).await["purchase_order"]
            .clone();
    let costs: Vec<(String, f64)> = after["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["description"].as_str().unwrap().to_owned(),
                i["unit_cost"].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        costs,
        vec![
            ("Ink".to_owned(), 3.25),
            ("Paper".to_owned(), 7.5),
            ("Pen".to_owned(), 2.5)
        ],
        "old lines keep their costs by id, the new line keeps its own"
    );
    assert_eq!(after["subtotal"], json!(84));
}

#[tokio::test]
async fn editing_a_stock_item_without_see_costs_keeps_supplier_unit_costs() {
    let app = app().await;
    let admin = app.admin().await;
    let keeper = app
        .with_permissions(&["view_inventory", "manage_stock_items"])
        .await;
    let supplier = new_supplier(&admin, "SUP1", "Supplier One").await;
    let made = admin
        .post(
            ITEMS,
            json!({
                "sku": "PEN",
                "name": "Pen",
                "default_cost": "4.00",
                "default_price": "9.00",
                "suppliers": [{"supplier_id": supplier, "unit_cost": "3.50", "is_preferred": true}]
            }),
        )
        .await;
    let item = ok_json(made, 201).await["item"].clone();
    let item_id = item["id"].as_i64().unwrap();
    let detail = ok_json(keeper.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
    let link_id = detail["suppliers"][0]["id"].as_i64().unwrap();
    assert_eq!(detail["suppliers"][0]["unit_cost"], Value::Null);
    assert_eq!(detail["item"]["default_cost"], Value::Null);
    assert_eq!(detail["item"]["default_price"], Value::Null);
    // A blank or zero cost from someone who cannot see costs must not erase the stored one.
    for cost in [Value::Null, json!("0")] {
        let reply = keeper
            .put(
                &format!("{ITEMS}/{item_id}"),
                json!({
                    "sku": "PEN",
                    "name": "Pen 2",
                    "currency_code": "EUR",
                    "default_cost": cost,
                    "default_price": cost,
                    "suppliers": [{
                        "id": link_id,
                        "supplier_id": supplier,
                        "unit_cost": cost,
                        "is_preferred": true
                    }]
                }),
            )
            .await;
        assert_eq!(reply.status, 200, "{}", reply.json);
        let after = ok_json(admin.get(&format!("{ITEMS}/{item_id}")).await, 200).await;
        assert_eq!(after["item"]["name"], "Pen 2");
        assert_eq!(after["item"]["default_cost"], json!(4), "{cost}");
        assert_eq!(after["item"]["default_price"], json!(9), "{cost}");
        assert_eq!(after["suppliers"][0]["unit_cost"], json!(3.5), "{cost}");
    }
}
