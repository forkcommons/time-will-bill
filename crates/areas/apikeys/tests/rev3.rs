//! Fix7 review rev3 proofs as normal tests: a non-admin never makes a key for an administrator.

use serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_apikeys::area()]).await
}

#[tokio::test]
async fn a_non_admin_with_manage_api_tokens_cannot_make_an_admin_owned_key() {
    let app = app().await;
    let admin = app.admin().await;
    let actor = app.with_permissions(&["manage_api_tokens"]).await;
    let reply = actor
        .post(
            "/api/v1/api-tokens",
            json!({
                "name": "admin's key",
                "user_id": admin.user_id,
                "scopes": ["read:invoices", "read:reports"]
            }),
        )
        .await;
    assert_eq!(reply.status, 403, "{}", reply.json);

    // A super admin target is refused the same way, also with a single scope or as text.
    let boss = app.role("super_admin").await;
    let text = actor
        .post(
            "/api/v1/api-tokens",
            json!({"name": "boss key", "user_id": boss.user_id, "scopes": "read:projects"}),
        )
        .await;
    assert_eq!(text.status, 403, "{}", text.json);

    // A non-admin may still make a key for a person who is not an administrator.
    let member = app.member().await;
    let allowed = actor
        .post(
            "/api/v1/api-tokens",
            json!({"name": "member key", "user_id": member.user_id, "scopes": ["read:projects"]}),
        )
        .await;
    assert_eq!(allowed.status, 201, "{}", allowed.json);

    // An administrator may make a key for an administrator.
    let by_admin = admin
        .post(
            "/api/v1/api-tokens",
            json!({"name": "boss key", "user_id": boss.user_id, "scopes": ["read:projects"]}),
        )
        .await;
    assert_eq!(by_admin.status, 201, "{}", by_admin.json);
    let admin_token = by_admin.json["api_token"]["id"].as_i64().unwrap();

    // A non-admin with manage_api_tokens does not see, switch off or delete an administrator's key.
    let listed = actor.get("/api/v1/api-tokens").await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    let names: Vec<&str> = listed.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(!names.contains(&"boss key"), "admin key hidden: {names:?}");
    let expiring = actor.get("/api/v1/api-tokens/expiring?days=400").await;
    assert_eq!(expiring.status, 200, "{}", expiring.json);
    assert!(
        !expiring.json["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == json!(admin_token)),
        "{}",
        expiring.json
    );
    let toggle = actor
        .post(
            &format!("/api/v1/api-tokens/{admin_token}/toggle"),
            json!({}),
        )
        .await;
    assert_eq!(toggle.status, 403, "{}", toggle.json);
    let delete = actor
        .delete(&format!("/api/v1/api-tokens/{admin_token}"))
        .await;
    assert_eq!(delete.status, 403, "{}", delete.json);
    let revoke = actor
        .post(
            &format!("/api/v1/api-tokens/{admin_token}/revoke"),
            json!({}),
        )
        .await;
    assert_eq!(revoke.status, 404, "{}", revoke.json);
    let rotate = actor
        .post(
            &format!("/api/v1/api-tokens/{admin_token}/rotate"),
            json!({}),
        )
        .await;
    assert_eq!(rotate.status, 404, "{}", rotate.json);
    // The admin key is still there and active for its owner.
    let still = admin.get("/api/v1/api-tokens").await;
    let row = still.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(admin_token))
        .expect("admin sees the admin key");
    assert_eq!(row["is_active"], true);
}
