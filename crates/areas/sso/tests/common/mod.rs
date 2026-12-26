#![allow(dead_code)]

use twb_core::axum::http::Method;
use twb_core::serde_json::Value;
use twb_core::testing::{Client, Reply, TestApp};

pub async fn app() -> TestApp {
    TestApp::new(vec![twb_sso::area(), twb_users::area()]).await
}

pub async fn set(app: &TestApp, key: &str, value: &str) {
    let key = key.to_owned();
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(&key, &value)).await;
}

pub async fn set_secret(app: &TestApp, key: &str, value: &str) {
    set(app, key, value).await;
}

pub fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in pairs {
        serializer.append_pair(key, value);
    }
    serializer.finish().into_bytes()
}

pub async fn post_form(client: &Client, path: &str, pairs: &[(&str, &str)]) -> Reply {
    client
        .send(
            Method::POST,
            path,
            "application/x-www-form-urlencoded",
            form(pairs),
        )
        .await
}

pub async fn post_form_with_basic(
    client: &Client,
    path: &str,
    basic: &str,
    pairs: &[(&str, &str)],
) -> Reply {
    client
        .clone()
        .with_header("authorization", format!("Basic {basic}"))
        .send(
            Method::POST,
            path,
            "application/x-www-form-urlencoded",
            form(pairs),
        )
        .await
}

pub async fn ok_json(reply: Reply, status: u16) -> Value {
    assert_eq!(reply.status, status, "{}", reply.text());
    reply.json
}

pub fn header(reply: &Reply, name: &str) -> String {
    reply
        .headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned()
}

pub fn location(reply: &Reply) -> String {
    header(reply, "location")
}

pub fn session_token(reply: &Reply) -> Option<String> {
    let cookie = header(reply, "set-cookie");
    let prefix = "twb_session=";
    let start = cookie.find(prefix)? + prefix.len();
    let rest = &cookie[start..];
    let end = rest.find(';').unwrap_or(rest.len());
    let value = rest[..end].to_owned();
    (!value.is_empty()).then_some(value)
}

pub fn client_with_session(app: &TestApp, token: &str) -> Client {
    app.anonymous()
        .with_header("cookie", format!("twb_session={token}"))
}

pub async fn settings_page_get(_app: &TestApp, client: &Client, id: &str) -> Value {
    let reply = client.get(&format!("/api/v1/settings/{id}")).await;
    ok_json(reply, 200).await
}

pub async fn save_settings(app: &TestApp, client: &Client, id: &str, body: Value) -> Value {
    let _ = app;
    let reply = client.put(&format!("/api/v1/settings/{id}"), body).await;
    ok_json(reply, 200).await
}

pub fn pkce_pair(verifier: &str) -> (String, String) {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(verifier.as_bytes()));
    (verifier.to_owned(), challenge)
}

pub async fn new_oauth_app(admin: &Client, body: Value) -> Value {
    let reply = admin.post("/api/v1/oauth/applications", body).await;
    ok_json(reply, 201).await
}

/// Creates a user row with a username and e-mail directly (for tests of links by e-mail and the last
/// administrator rules).
pub async fn add_user(app: &TestApp, username: &str, email: &str, role: &str) -> i64 {
    let username = username.to_owned();
    let email = email.to_owned();
    let role = role.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, email, role, created_at, is_active) VALUES (?1, ?2, ?3, ?4, 1)",
            twb_core::rusqlite::params![username, email, role, tx.now()],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
             SELECT ?1, id, ?3 FROM roles WHERE name = ?2",
            twb_core::rusqlite::params![id, role, tx.now()],
        )?;
        Ok(id)
    })
    .await
}

pub fn json_str(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}
