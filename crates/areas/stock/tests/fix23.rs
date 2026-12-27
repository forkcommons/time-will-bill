//! fix23: the supplier's saved address matches in every language's case (review 13 finding 9).

use twb_core::serde_json::json;
use twb_core::testing::TestApp;

const SUPPLIERS: &str = "/api/v1/inventory/suppliers";
const ORDERS: &str = "/api/v1/inventory/purchase-orders";

#[tokio::test]
async fn a_saved_supplier_address_with_non_ascii_case_still_matches_without_see_costs() {
    let app = TestApp::new(vec![twb_stock::area(), twb_prices::area()]).await;
    let admin = app.admin().await;
    let supplier = admin
        .post(
            SUPPLIERS,
            json!({"code": "S1", "name": "Parts Ltd", "email": "JÖRG@example.test"}),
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
    let order_id = made.json["purchase_order"]["id"].as_i64().unwrap();
    let buyer = app
        .with_permissions(&["view_inventory", "manage_purchase_orders"])
        .await;
    let sent = buyer
        .post(
            &format!("{ORDERS}/{order_id}/email"),
            json!({"recipient": "jörg@example.test"}),
        )
        .await;
    assert_eq!(
        sent.status, 200,
        "a saved supplier address with non-ASCII case must match: {}",
        sent.json
    );
    let other = buyer
        .post(
            &format!("{ORDERS}/{order_id}/email"),
            json!({"recipient": "öster@example.test"}),
        )
        .await;
    assert_eq!(other.status, 403, "{}", other.json);
}
