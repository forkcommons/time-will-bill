//! Agent-Ready Standard v1.0 human-only gate: user mutations reject ALL API keys (even
//! `admin:all`) with `403 forbidden`; read-only `GET /api/v1/users` keeps `admin:all` scoping.

use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_users::area()]).await
}

#[tokio::test]
async fn an_admin_all_key_cannot_mutate_users_and_read_scope_stays_restricted() {
    let app = app().await;
    let admin = app.admin().await;
    let key = app.api_key(&admin, &["admin:all"]).await;
    let created = key
        .post(
            "/api/v1/users",
            json!({"username": "keymade", "password": "a-test-password", "role": "user", "full_name": "Key Made"}),
        )
        .await;
    assert_eq!(created.status, 403, "{}", created.json);
    assert_eq!(created.json["code"], "forbidden");

    let edited = key
        .put(
            &format!("/api/v1/users/{}", admin.user_id),
            json!({"full_name": "Key Changed"}),
        )
        .await;
    assert_eq!(edited.status, 403, "{}", edited.json);
    assert_eq!(edited.json["code"], "forbidden");

    // Read-only listing still works for admin:all keys.
    let list_ok = key.get("/api/v1/users").await;
    assert_eq!(list_ok.status, 200, "{}", list_ok.json);

    let other = app.api_key(&admin, &["read:users"]).await;
    let refused = other
        .post(
            "/api/v1/users",
            json!({"username": "nomade", "password": "a-test-password", "role": "user"}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    let refused_edit = other
        .put(
            &format!("/api/v1/users/{}", admin.user_id),
            json!({"full_name": "No"}),
        )
        .await;
    assert_eq!(refused_edit.status, 403, "{}", refused_edit.json);
    let refused_list = other.get("/api/v1/users").await;
    assert_eq!(refused_list.status, 403, "{}", refused_list.json);
}
