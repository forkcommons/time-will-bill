//! Review 9 on the whole program: client identities and the office doors, company sign-in, and
//! the hidden accounts of an earlier build.

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::{Client, Reply, TestApp};

async fn app() -> TestApp {
    TestApp::new(twb_server::areas()).await
}

async fn make_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, status, created_at, updated_at)
             VALUES (?1, 'client@example.test', 'active', ?2, ?2)",
            params![name, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

fn cookie_of(reply: &Reply) -> String {
    reply
        .headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|text| {
            text.split(';')
                .next()?
                .strip_prefix("twb_session=")
                .map(str::to_owned)
        })
        .expect("a twb_session cookie")
}

fn with_cookie(app: &TestApp, cookie: &str) -> Client {
    app.anonymous()
        .with_header("cookie", format!("twb_session={cookie}"))
}

async fn native_client(app: &TestApp, client_id: i64, username: &str) -> Client {
    let hash = twb_core::auth::hash_password("clientpass1").unwrap();
    let uname = username.to_owned();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = ?1, portal_password_hash = ?2
             WHERE id = ?3",
            params![uname, hash, client_id],
        )?;
        Ok(())
    })
    .await;
    let login = app
        .anonymous()
        .post(
            "/api/v1/client-portal/login",
            json!({"username": username, "password": "clientpass1"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    with_cookie(app, &cookie_of(&login))
}

async fn call(client: &Client, method: &str, path: &str) -> Reply {
    match method {
        "GET" => client.get(path).await,
        "POST" => client.post(path, json!({})).await,
        "PUT" => client.put(path, json!({})).await,
        "PATCH" => client.patch(path, json!({})).await,
        "DELETE" => client.delete(path).await,
        other => panic!("unexpected method {other} for {path}"),
    }
}

// ---------------------------------------------------------------------------
// Proof 11: every door closed to a client cookie, client-bound key, portal-only app
// token and OAuth token of a portal-only account; the marked doors stay open.
// ---------------------------------------------------------------------------
#[tokio::test]
async fn every_office_door_is_closed_to_client_identities() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let acme = make_client(&app, "Acme").await;
    let cookie_client = native_client(&app, acme, "acme-portal").await;
    // A client key counts against its limit on every door: keep the loop under it.
    app.write(|tx| {
        tx.set_setting("api_token_rate_limit_per_minute", "100000")?;
        tx.set_setting("api_token_rate_limit_per_hour", "100000")
    })
    .await;

    // A client-bound API key.
    let bound_token = app
        .write(move |tx| {
            let (id, plain) = twb_core::auth::create_api_token(
                tx,
                admin_id,
                "Client key",
                &["portal:read", "read:users"],
                None,
            )?;
            tx.execute(
                "UPDATE api_tokens SET client_id = ?1 WHERE id = ?2",
                params![acme, id],
            )?;
            Ok(plain)
        })
        .await;
    let bound_key = app
        .anonymous()
        .with_header("authorization", format!("Bearer {bound_token}"))
        .without_header("x-twb");

    // A portal-only user with an app token (the old portal-only account).
    let hash = twb_core::auth::hash_password("password123").unwrap();
    let (portal_only_id, portal_only_token) = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, created_at, is_active) VALUES ('portalonly', ?1, 'user', ?2, 1, 1, ?3, 1)",
                params![hash, acme, tx.now()],
            )?;
            let id = tx.last_insert_rowid();
            let (_, token) =
                twb_core::auth::create_api_token(tx, id, "App login", &["read:invoices"], None)?;
            Ok((id, token))
        })
        .await;
    assert!(portal_only_id > 0);
    let portal_only_key = app
        .anonymous()
        .with_header("authorization", format!("Bearer {portal_only_token}"))
        .without_header("x-twb");

    // An OAuth access token of the portal-only account.
    let oauth_plain = "tto_0000000000000000rev9example".to_owned();
    let oauth_mac = app
        .read({
            let token = oauth_plain.clone();
            move |r| Ok(twb_core::auth::token_hash(r, &token))
        })
        .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO oauth_applications (client_id, name, owner_user_id, redirect_uris,
                 allowed_scopes, grant_types, is_confidential, is_active, created_at, updated_at)
             VALUES ('rev9app', 'rev9', ?1, '[\"http://localhost/cb\"]', '', '[\"authorization_code\"]', 1, 1, ?2, ?2)",
            params![admin_id, now],
        )?;
        let app_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO oauth_access_tokens (token_hash, token_prefix, application_id, user_id,
                 scopes, expires_at, created_at)
             VALUES (?1, 'tto_rev9', ?2, ?3, 'read:invoices,read:payments,read:clients,read:projects',
                 '2099-01-01T00:00:00Z', ?4)",
            params![oauth_mac, app_id, portal_only_id, now],
        )?;
        Ok(())
    })
    .await;
    let oauth_key = app
        .anonymous()
        .with_header("authorization", format!("Bearer {oauth_plain}"))
        .without_header("x-twb");

    let described = twb_core::describe::describe(twb_server::areas()).expect("describe");
    let routes = described["routes"].as_array().expect("routes");
    let identities: Vec<(&str, &Client)> = vec![
        ("client cookie", &cookie_client),
        ("client-bound API key", &bound_key),
        ("portal-only app token", &portal_only_key),
        ("portal-only OAuth token", &oauth_key),
    ];
    let mut checked = 0;
    for route in routes {
        if route["client"].as_bool() == Some(true) {
            continue;
        }
        let method = route["method"].as_str().expect("method");
        let path = route["path"].as_str().expect("path");
        let concrete = path
            .split('/')
            .map(|part| {
                if part.starts_with('{') && part.ends_with('}') {
                    "1"
                } else {
                    part
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        for (name, who) in &identities {
            let reply = call(who, method, &concrete).await;
            assert_eq!(
                reply.status, 403,
                "{name}: {method} {path} answered {}: {}",
                reply.status, reply.json
            );
        }
        checked += 1;
    }
    assert!(checked > 100, "only {checked} doors checked");

    // The marked doors stay open for the client cookie.
    assert_eq!(
        cookie_client
            .get("/api/v1/client-portal/profile")
            .await
            .status,
        200
    );
    assert_eq!(
        cookie_client
            .get("/uploads/portal_customization/does-not-exist.png")
            .await
            .status,
        404
    );
    // Client keys are not accepted on the client doors (the doors name no token scope).
    assert_eq!(
        bound_key.get("/api/v1/client-portal/profile").await.status,
        403
    );
    // Sign-out is open to the client cookie.
    assert_eq!(
        cookie_client
            .post("/api/v1/auth/logout", json!({}))
            .await
            .status,
        204
    );
}

// ---------------------------------------------------------------------------
// Proof 12: company sign-in only (auth_method oidc) is bypassed by the portal login
// ---------------------------------------------------------------------------
#[tokio::test]
async fn company_sign_in_only_holds_at_the_portal_door() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let member = app.member().await;
    let id = member.user_id;
    let hash = twb_core::auth::hash_password("companystaff1").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = ?1, client_id = ?2, client_portal_enabled = 1,
                 portal_only = 0, auth_provider = 'local' WHERE id = ?3",
            params![hash, acme, id],
        )?;
        Ok(())
    })
    .await;
    app.write(|tx| tx.set_setting("auth_method", "oidc")).await;
    let core = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "member1", "password": "companystaff1"}),
        )
        .await;
    assert_eq!(
        core.status, 401,
        "the office door refuses a local password under company sign-in only: {}",
        core.json
    );
    let portal = app
        .anonymous()
        .post(
            "/api/v1/client-portal/login",
            json!({"username": "member1", "password": "companystaff1"}),
        )
        .await;
    assert_eq!(portal.status, 401, "{}", portal.json);
    assert!(portal.headers.get("set-cookie").is_none());
}

// ---------------------------------------------------------------------------
// A hidden account of an earlier build, under sign-in without passwords
// ---------------------------------------------------------------------------
#[tokio::test]
async fn sign_in_without_passwords_never_signs_in_a_hidden_portal_account() {
    let app = app().await;
    let _admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    app.write(move |tx| {
        tx.execute(
            "INSERT OR IGNORE INTO roles (name, created_at, updated_at) VALUES ('client_portal', ?1, ?1)",
            [tx.now()],
        )?;
        tx.execute(
            "INSERT INTO users (username, full_name, role, is_active, client_id,
                 client_portal_enabled, portal_only, created_at)
             VALUES ('portal-client-1', 'Acme', 'client_portal', 1, ?1, 1, 0, ?2)",
            params![acme, tx.now()],
        )?;
        Ok(())
    })
    .await;
    // Default sign-in: no password hash, so refused.
    let local = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "portal-client-1", "password": ""}),
        )
        .await;
    assert_eq!(local.status, 401, "{}", local.json);
    // Office with sign-in method none.
    app.write(|tx| tx.set_setting("auth_method", "none")).await;
    let login = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "portal-client-1", "password": ""}),
        )
        .await;
    assert_eq!(login.status, 401, "{}", login.json);
    // The kiosk has its own door.
    app.write(|tx| tx.set_setting("kiosk_mode_enabled", "true"))
        .await;
    let kiosk = app
        .anonymous()
        .post(
            "/api/v1/kiosk/login",
            json!({"username": "portal-client-1"}),
        )
        .await;
    assert_eq!(kiosk.status, 401, "{}", kiosk.json);
    // The same kiosk door lets a person without the portal role in.
    let name = app.member().await.username.clone();
    let control = app
        .anonymous()
        .post("/api/v1/kiosk/login", json!({ "username": name }))
        .await;
    assert_eq!(control.status, 200, "{}", control.json);
}

#[tokio::test]
async fn sign_in_without_passwords_refuses_a_portal_role_at_the_portal_door() {
    let app = app().await;
    let _admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, role, is_active, client_id, client_portal_enabled,
                 portal_only, created_at)
             VALUES ('hidden', 'client_portal', 1, ?1, 1, 1, ?2)",
            params![acme, tx.now()],
        )?;
        Ok(())
    })
    .await;
    app.write(|tx| tx.set_setting("auth_method", "none")).await;
    let login = app
        .anonymous()
        .post(
            "/api/v1/client-portal/login",
            json!({"username": "hidden", "password": "anything"}),
        )
        .await;
    assert_eq!(login.status, 401, "{}", login.json);
    // The same set-up with another role signs in.
    app.write(|tx| {
        tx.execute(
            "UPDATE users SET role = 'user' WHERE username = 'hidden'",
            [],
        )?;
        Ok(())
    })
    .await;
    let control = app
        .anonymous()
        .post(
            "/api/v1/client-portal/login",
            json!({"username": "hidden", "password": "anything"}),
        )
        .await;
    assert_eq!(control.status, 200, "{}", control.json);
}
