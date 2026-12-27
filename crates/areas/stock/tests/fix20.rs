//! fix20: purchase orders are costs (totals need see_costs), mail goes only to the supplier's
//! saved address without see_costs, and the devaluation error does not show the stored cost.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

const SUPPLIERS: &str = "/api/v1/inventory/suppliers";
const ORDERS: &str = "/api/v1/inventory/purchase-orders";

async fn app() -> TestApp {
    TestApp::new(vec![twb_stock::area(), twb_prices::area()]).await
}

async fn order(admin: &twb_core::testing::Client) -> i64 {
    let supplier = admin
        .post(
            SUPPLIERS,
            json!({"code": "S1", "name": "Parts Ltd", "email": "orders@example.test"}),
        )
        .await;
    assert_eq!(supplier.status, 201, "{}", supplier.json);
    let supplier_id = supplier.json["supplier"]["id"].as_i64().unwrap();
    let made = admin
        .post(
            ORDERS,
            json!({"supplier_id": supplier_id,
                   "items": [{"description": "Part", "quantity_ordered": 2, "unit_cost": "5.00"}]}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    made.json["purchase_order"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn a_purchase_order_is_a_cost_in_json_and_csv_and_its_mail_needs_the_suppliers_address() {
    let app = app().await;
    let admin = app.admin().await;
    let order_id = order(&admin).await;
    let buyer = app
        .with_permissions(&["view_inventory", "manage_purchase_orders"])
        .await;
    let only_prices = app
        .with_permissions(&["view_inventory", "see_prices"])
        .await;
    // The PDF door wants see_costs.
    assert_eq!(
        buyer.get(&format!("{ORDERS}/{order_id}/pdf")).await.status,
        403
    );
    // The order's money is a cost, also for a person who sees prices.
    let detail = only_prices.get(&format!("{ORDERS}/{order_id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    let po = &detail.json["purchase_order"];
    assert!(po["total_amount"].is_null(), "{po}");
    assert!(po["subtotal"].is_null(), "{po}");
    assert!(po["tax_amount"].is_null(), "{po}");
    assert!(po["shipping_cost"].is_null(), "{po}");
    assert!(po["items"][0]["unit_cost"].is_null(), "{po}");
    assert!(po["items"][0]["line_total"].is_null(), "{po}");
    let csv = only_prices
        .get("/api/v1/inventory/purchase-orders/export.csv")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    assert!(!csv.text().contains("10.00"), "{}", csv.text());
    assert!(!csv.text().contains("10"), "{}", csv.text());

    // A person who sees costs sees the order's money, also without see_prices.
    let only_costs = app.with_permissions(&["view_inventory", "see_costs"]).await;
    let detail = only_costs.get(&format!("{ORDERS}/{order_id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(
        detail.json["purchase_order"]["total_amount"].as_f64(),
        Some(10.0),
        "{}",
        detail.json
    );
    assert_eq!(
        detail.json["purchase_order"]["items"][0]["line_total"].as_f64(),
        Some(10.0)
    );
    let csv = only_costs
        .get("/api/v1/inventory/purchase-orders/export.csv")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    assert!(csv.text().contains(",10,0,0,10"), "{}", csv.text());

    // Mail: the saved supplier address works; any other address is 403.
    let saved = buyer
        .post(&format!("{ORDERS}/{order_id}/email"), json!({}))
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let same = buyer
        .post(
            &format!("{ORDERS}/{order_id}/email"),
            json!({"recipient": "orders@example.test"}),
        )
        .await;
    assert_eq!(same.status, 200, "{}", same.json);
    let elsewhere = buyer
        .post(
            &format!("{ORDERS}/{order_id}/email"),
            json!({"recipient": "elsewhere@example.test"}),
        )
        .await;
    assert_eq!(elsewhere.status, 403, "{}", elsewhere.json);
    // With see_costs an arbitrary address is still allowed.
    let by_admin = admin
        .post(
            &format!("{ORDERS}/{order_id}/email"),
            json!({"recipient": "elsewhere@example.test"}),
        )
        .await;
    assert_eq!(by_admin.status, 200, "{}", by_admin.json);
}

#[tokio::test]
async fn the_devaluation_error_does_not_show_the_stored_cost_without_see_costs() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (item, wh) = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO stock_items (sku, name, unit, default_cost, default_price, currency_code,
                   is_active, is_trackable, created_at, updated_at, created_by)
                 VALUES ('S1', 'Widget', 'pcs', 125000, 250000, 'EUR', 1, 1, ?1, ?1, ?2)",
                params![tx.now(), admin_id],
            )?;
            let item = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO warehouses (name, code, is_active, created_at, updated_at, created_by)
                 VALUES ('Main', 'W1', 1, ?1, ?1, ?2)",
                params![tx.now(), admin_id],
            )?;
            Ok((item, tx.last_insert_rowid()))
        })
        .await;
    let buyer = app.with_permissions(&["manage_stock_movements"]).await;
    let reply = buyer
        .post(
            "/api/v1/inventory/movements",
            json!({
                "movement_type": "devaluation",
                "stock_item_id": item,
                "warehouse_id": wh,
                "quantity": "1",
                "devalue_method": "fixed",
                "devalue_unit_cost": "9999.0000"
            }),
        )
        .await;
    let text = reply.json.to_string();
    assert_eq!(reply.status, 400, "{text}");
    assert!(!text.contains("12.5"), "{text}");
    assert!(text.contains("original cost"), "{text}");
    // The person who may see costs still gets both numbers.
    let seen: Value = admin
        .post(
            "/api/v1/inventory/movements",
            json!({
                "movement_type": "devaluation",
                "stock_item_id": item,
                "warehouse_id": wh,
                "quantity": "1",
                "devalue_method": "fixed",
                "devalue_unit_cost": "9999.0000"
            }),
        )
        .await
        .json;
    assert!(seen.to_string().contains("12.5"), "{seen}");
}
