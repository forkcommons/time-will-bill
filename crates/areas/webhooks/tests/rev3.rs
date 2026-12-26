//! Fix7 review rev3 proofs as normal tests: webhooks need `manage_webhooks`.

use serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_webhooks::area()]).await
}

#[tokio::test]
async fn a_member_without_manage_webhooks_cannot_make_or_list_webhooks() {
    let app = app().await;
    let member = app.member().await;
    let id = member.user_id;
    let has: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM user_roles ur
                 JOIN roles ro ON ro.id = ur.role_id
                 JOIN role_permissions rp ON rp.role_id = ro.id
                 JOIN permissions p ON p.id = rp.permission_id
                 WHERE ur.user_id = ?1 AND p.name = 'manage_webhooks'",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(has, 0);

    let reply = member
        .post(
            "/api/v1/webhooks",
            json!({
                "name": "my hook",
                "url": "https://hooks.example.test/hook",
                "events": ["*"],
                "generate_secret": true
            }),
        )
        .await;
    assert_eq!(reply.status, 403, "{}", reply.json);

    let list = member.get("/api/v1/webhooks").await;
    assert_eq!(list.status, 403, "{}", list.json);

    let events = member.get("/api/v1/webhooks/events").await;
    assert_eq!(events.status, 403, "{}", events.json);
}

#[tokio::test]
async fn an_admin_and_a_key_with_the_webhook_scope_may_use_webhooks() {
    let app = app().await;
    let admin = app.admin().await;
    let created = admin
        .post(
            "/api/v1/webhooks",
            json!({
                "name": "a hook",
                "url": "https://hooks.example.test/hook",
                "events": ["invoice.paid"],
                "generate_secret": true
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["webhook"]["id"].as_i64().unwrap();
    assert_eq!(admin.get("/api/v1/webhooks").await.status, 200);
    assert_eq!(
        admin.get(&format!("/api/v1/webhooks/{id}")).await.status,
        200
    );

    // A key with the write scope can list and change webhooks, also for a member.
    let member = app.member().await;
    let scoped = app
        .api_key(&member, &["read:webhooks", "write:webhooks"])
        .await;
    assert_eq!(scoped.get("/api/v1/webhooks").await.status, 200);
    let read_only = app.api_key(&member, &["read:webhooks"]).await;
    let refused = read_only
        .post(
            "/api/v1/webhooks",
            json!({
                "name": "no write",
                "url": "https://hooks.example.test/hook",
                "events": ["invoice.paid"]
            }),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
}
