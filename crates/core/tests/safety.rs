//! Faults that were found in the base, one test for each.

use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::*;

fn owner() -> Area {
    Area::new("owner").price_keys(&["fee_of_owner"]).cost_keys(&["cost_of_owner"])
}

#[tokio::test]
async fn a_price_key_of_one_area_is_hidden_in_the_replies_of_all() {
    let other = Area::new("other").routes(|r| {
        r.get("/api/v1/other", Need::signed_in(), || async {
            Json(json!({"fee_of_owner": 5, "cost_of_owner": 6}))
        })
    });
    let app = TestApp::new(vec![owner(), other]).await;
    let member = app.member().await;
    assert_eq!(
        member.get("/api/v1/other").await.json,
        json!({"fee_of_owner": null, "cost_of_owner": null})
    );
}
