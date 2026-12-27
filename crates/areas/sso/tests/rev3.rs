//! Fix7 review rev3 proofs as normal tests: company sign-in only, auth_method none, OAuth next.

use serde_json::json;
use twb_core::testing::TestApp;
use twb_core::{auth, rusqlite::params};

async fn sso_app() -> TestApp {
    TestApp::new(vec![twb_sso::area()]).await
}

async fn app() -> TestApp {
    TestApp::new(vec![twb_sso::area(), twb_users::area()]).await
}

async fn set(app: &TestApp, key: &'static str, value: &'static str) {
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(key, &value)).await;
}

async fn add_local_user(app: &TestApp, username: &str, password: Option<&str>, role: &str) -> i64 {
    let hash = password.map(|p| auth::hash_password(p).unwrap());
    let username = username.to_owned();
    let role = role.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, email, role, is_active, created_at, auth_provider, password_hash)
             VALUES (?1, ?2, ?3, 1, ?4, 'local', ?5)",
            params![username, format!("{username}@example.test"), role, tx.now(), hash],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
             SELECT ?1, id, ?3 FROM roles WHERE name = ?2",
            params![id, role, tx.now()],
        )?;
        Ok(id)
    })
    .await
}

async fn clear_tries(app: &TestApp) {
    app.write(|tx| {
        tx.execute("DELETE FROM core_login_attempts", [])?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn company_sign_in_only_refuses_local_passwords_and_app_tokens() {
    let app = sso_app().await;
    add_local_user(&app, "member", Some("a-test-password"), "user").await;
    for method in ["oidc", "saml", "ldap"] {
        set(&app, "auth_method", method).await;
        for token in [false, true] {
            clear_tries(&app).await;
            let reply = app
                .anonymous()
                .post(
                    "/api/v1/auth/login",
                    json!({"username": "member", "password": "a-test-password", "token": token}),
                )
                .await;
            println!(
                "auth_method={method} token={token}: status={} body={}",
                reply.status, reply.json
            );
            assert_eq!(
                reply.status, 401,
                "local password sign-in must be refused when auth_method={method}"
            );
            assert!(
                !reply.headers.contains_key("set-cookie"),
                "no session cookie with a local password under {method}"
            );
            assert!(
                reply.json.get("token").is_none(),
                "no app token under {method}"
            );
        }
    }
    // The last administrator is no exception: local passwords are off with company sign-in only.
    let admin_id = add_local_user(&app, "boss", Some("a-test-password"), "admin").await;
    app.write(move |tx| {
        tx.execute("DELETE FROM users WHERE id <> ?1", [admin_id])?;
        Ok(())
    })
    .await;
    for method in ["oidc", "saml", "ldap"] {
        set(&app, "auth_method", method).await;
        clear_tries(&app).await;
        let reply = app
            .anonymous()
            .post(
                "/api/v1/auth/login",
                json!({"username": "boss", "password": "a-test-password"}),
            )
            .await;
        assert_eq!(
            reply.status, 401,
            "the last admin is no exception under {method}"
        );
    }
    // Local sign-in still works when the method includes local.
    set(&app, "auth_method", "local").await;
    clear_tries(&app).await;
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "boss", "password": "a-test-password", "token": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert!(reply.json["token"].is_string());
}

#[tokio::test]
async fn auth_method_none_lets_a_person_without_password_in_but_never_an_administrator() {
    let app = sso_app().await;
    set(&app, "auth_method", "none").await;
    add_local_user(&app, "trusted", None, "user").await;
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "trusted", "password": ""}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert!(reply.headers.contains_key("set-cookie"));

    // An administrator without a password never gets in passwordless (legacy role column admin).
    add_local_user(&app, "boss", None, "admin").await;
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "boss", "password": ""}),
        )
        .await;
    println!(
        "admin without password under none: status={} body={}",
        reply.status, reply.json
    );
    assert_ne!(
        reply.status, 200,
        "an administrator must never sign in without a password"
    );
    assert!(!reply.headers.contains_key("set-cookie"));

    // An administrator with a password must type it, even under none.
    add_local_user(&app, "chief", Some("a-test-password"), "admin").await;
    let wrong = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "chief", "password": ""}),
        )
        .await;
    assert_ne!(
        wrong.status, 200,
        "admin password cannot be skipped under none"
    );
    let right = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "chief", "password": "a-test-password"}),
        )
        .await;
    assert_eq!(right.status, 200, "{}", right.json);

    // An administrator without a password can set one of 8+ characters at sign-in.
    let short = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "boss", "password": "short"}),
        )
        .await;
    assert_eq!(short.status, 400, "{}", short.json);
    let set_one = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "boss", "password": "a-new-long-password"}),
        )
        .await;
    assert_eq!(set_one.status, 200, "{}", set_one.json);
}

#[tokio::test]
async fn forgot_password_does_not_send_links_when_local_passwords_are_off() {
    let app = app().await;
    set(&app, "app_base_url", "http://office.test").await;
    add_local_user(&app, "member", Some("a-test-password"), "user").await;
    app.write(|tx| {
        tx.execute(
            "UPDATE users SET email = 'member@example.test' WHERE username = 'member'",
            [],
        )?;
        Ok(())
    })
    .await;
    for method in ["oidc", "saml", "ldap", "none"] {
        set(&app, "auth_method", method).await;
        clear_tries(&app).await;
        let reply = app
            .anonymous()
            .post("/api/v1/auth/forgot", json!({"identifier": "member"}))
            .await;
        assert_eq!(reply.status, 200, "same reply always: {}", reply.json);
        assert_eq!(
            app.mails().await.len(),
            0,
            "no reset mail may go out when auth_method={method}"
        );
    }
    set(&app, "auth_method", "local").await;
    let _ = app
        .anonymous()
        .post("/api/v1/auth/forgot", json!({"identifier": "member"}))
        .await;
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    // A reset link that was mailed before the office turned local passwords off stops working too.
    let start = mails[0].text.find("/reset-password/").unwrap() + "/reset-password/".len();
    let token: String = mails[0].text[start..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    assert!(!token.is_empty());
    set(&app, "auth_method", "oidc").await;
    let checked = app
        .anonymous()
        .get(&format!("/api/v1/auth/reset/{token}"))
        .await;
    assert_eq!(checked.status, 400, "{}", checked.json);
    let posted = app
        .anonymous()
        .post(
            &format!("/api/v1/auth/reset/{token}"),
            json!({"new_password": "a-new-password", "confirm_password": "a-new-password"}),
        )
        .await;
    assert_eq!(posted.status, 400, "{}", posted.json);
    set(&app, "auth_method", "local").await;
    let ok = app
        .anonymous()
        .post(
            &format!("/api/v1/auth/reset/{token}"),
            json!({"new_password": "a-new-password", "confirm_password": "a-new-password"}),
        )
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
}

#[tokio::test]
async fn the_oauth_authorize_redirect_keeps_the_return_address() {
    let app = sso_app().await;
    let admin = app.admin().await;
    let created = admin
        .post(
            "/api/v1/oauth/applications",
            json!({
                "name": "Client App",
                "redirect_uris": ["https://app.example.test/cb"],
                "allowed_scopes": "read:projects",
                "is_confidential": true
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let client_id = created.json["client_id"].as_str().unwrap().to_owned();
    let path = format!(
        "/oauth/authorize?client_id={client_id}&redirect_uri=https%3A%2F%2Fapp.example.test%2Fcb&response_type=code&scope=read%3Aprojects&state=xyz&code_challenge=abc&code_challenge_method=S256"
    );
    let reply = app
        .anonymous()
        .with_header("accept", "text/html")
        .get(&path)
        .await;
    let location = reply
        .headers
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .unwrap_or_default();
    println!(
        "authorize while signed out: status={} location={location:?}",
        reply.status
    );
    assert_eq!(reply.status, 302);
    assert!(
        location.starts_with("/sign-in?next="),
        "the redirect to sign-in must carry the authorize address as next, got {location}"
    );
    let next = url::form_urlencoded::parse(
        location
            .split_once('?')
            .map(|(_, q)| q)
            .unwrap_or("")
            .as_bytes(),
    )
    .find(|(k, _)| k == "next")
    .map(|(_, v)| v.into_owned())
    .unwrap_or_default();
    assert!(
        next.starts_with("/oauth/authorize?"),
        "next must be the authorize address: {next}"
    );
    assert!(next.contains("client_id="), "{next}");
}
