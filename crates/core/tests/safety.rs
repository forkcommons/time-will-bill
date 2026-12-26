//! Faults that were found in the base, one test for each.

use twb_core::serde_json::json;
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

/// A person with a password, for the sign-in door.
async fn with_password(app: &TestApp, name: &'static str) {
    let hash = auth::hash_password("a-test-password").unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, password_hash, created_at) VALUES (?1, ?2, ?3)",
            (name, hash, tx.now()),
        )?;
        Ok(())
    })
    .await;
}

fn login(name: &str, password: &str) -> twb_core::serde_json::Value {
    json!({"username": name, "password": password})
}

#[tokio::test]
async fn every_forwarded_for_line_is_read() {
    let app = TestApp::new(vec![]).await;
    app.admin().await;
    app.write(|tx| tx.set_setting("trusted_proxies", "127.0.0.1")).await;
    // The first line comes from the visitor, the second is added by the proxy.
    app.anonymous()
        .with_header("x-forwarded-for", "203.0.113.5")
        .with_header("x-forwarded-for", "192.0.2.9")
        .post("/api/v1/auth/login", login("nobody", "wrong-password"))
        .await;
    let seen: String = app
        .read(|r| Ok(r.query_row("SELECT ip_address FROM core_login_attempts", [], |x| x.get(0))?))
        .await;
    assert_eq!(seen, "192.0.2.9");
}

#[tokio::test]
async fn the_cookie_is_secure_when_the_web_address_is_https() {
    let app = TestApp::new(vec![]).await;
    with_password(&app, "pat").await;
    app.write(|tx| tx.set_setting("app_base_url", "https://office.example.com"))
        .await;
    let reply = app
        .anonymous()
        .post("/api/v1/auth/login", login("pat", "a-test-password"))
        .await;
    assert!(reply.headers["set-cookie"].to_str().unwrap().contains("; Secure"));
}

fn open_doors() -> Area {
    async fn who(c: Ctx) -> Result<Json<twb_core::serde_json::Value>> {
        Ok(Json(json!({"person": c.user().ok().map(|u| u.id)})))
    }
    Area::new("doors").routes(|r| {
        r.get("/api/v1/open", Need::public("test"), who)
            .get("/api/v1/open-for-keys", Need::public("test").token("read:x"), who)
            .post("/api/v1/open", Need::public("test"), who)
    })
}

#[tokio::test]
async fn a_key_is_a_person_on_an_open_door_only_with_the_scope_of_the_door() {
    let app = TestApp::new(vec![open_doors()]).await;
    let member = app.member().await;
    let key = app.api_key(&member, &["read:x"]).await;
    let other = app.api_key(&member, &["read:y"]).await;
    assert_eq!(key.get("/api/v1/open").await.json["person"], json!(null));
    assert_eq!(other.get("/api/v1/open-for-keys").await.json["person"], json!(null));
    assert_eq!(key.get("/api/v1/open-for-keys").await.json["person"], member.user_id);
}

#[tokio::test]
async fn a_change_on_an_open_door_needs_the_header_when_there_is_a_session() {
    let app = TestApp::new(vec![open_doors()]).await;
    let member = app.member().await;
    let forged = member.clone().without_header("x-twb");
    assert_eq!(forged.post("/api/v1/open", json!({})).await.status, 403);
    assert_eq!(forged.get("/api/v1/open").await.status, 200);
    assert_eq!(member.post("/api/v1/open", json!({})).await.status, 200);
    let nobody = app.anonymous().without_header("x-twb");
    assert_eq!(nobody.post("/api/v1/open", json!({})).await.status, 200);
}
