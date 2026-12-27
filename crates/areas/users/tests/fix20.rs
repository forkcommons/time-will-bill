//! fix20 plan line 94: an API key with `admin:all` makes and changes a person; a key without it
//! gets 403.

use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_users::area()]).await
}

#[tokio::test]
async fn an_admin_all_key_makes_and_edits_a_person_and_another_key_gets_403() {
    let app = app().await;
    let admin = app.admin().await;
    let key = app.api_key(&admin, &["admin:all"]).await;
    let created = key
        .post(
            "/api/v1/users",
            json!({"username": "keymade", "password": "a-test-password", "role": "user", "full_name": "Key Made"}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["user"]["id"].as_i64().expect("id");
    let edited = key
        .put(
            &format!("/api/v1/users/{id}"),
            json!({"full_name": "Key Changed"}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["user"]["full_name"], "Key Changed");

    let other = app.api_key(&admin, &["read:users"]).await;
    let refused = other
        .post(
            "/api/v1/users",
            json!({"username": "nomade", "password": "a-test-password", "role": "user"}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    let refused_edit = other
        .put(&format!("/api/v1/users/{id}"), json!({"full_name": "No"}))
        .await;
    assert_eq!(refused_edit.status, 403, "{}", refused_edit.json);
    let refused_list = other.get("/api/v1/users").await;
    assert_eq!(refused_list.status, 403, "{}", refused_list.json);
}
