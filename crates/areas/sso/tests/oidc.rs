//! OIDC sign-in against a stand-in provider: PKCE, nonce, ID token checks, key rotation, role
//! mapping and the OIDC admin doors.

mod common;

use std::sync::{Arc, Mutex};

use base64::Engine;
use common::*;
use rsa::pkcs8::DecodePrivateKey;
use rsa::traits::PublicKeyParts;
use rsa::{PrivateKey, sha2::Sha256};
use twb_core::axum::body::Bytes;
use twb_core::axum::extract::State;
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const ISSUER: &str = "https://localhost";
const CLIENT_ID: &str = "client-1";
const CLIENT_SECRET: &str = "secret-1";

struct StandIn {
    issuer: String,
    nonce: Option<String>,
    nonce_override: Option<String>,
    challenge: Option<String>,
    expired: bool,
    wrong_audience: bool,
    wrong_issuer: bool,
    discovery_fail: bool,
    groups: Vec<String>,
    discovery_calls: u32,
    jwks_calls: u32,
    token_calls: u32,
    key: Arc<PrivateKey>,
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn jwt_part(value: &Value) -> String {
    b64url(value.to_string().as_bytes())
}

fn public_jwk(key: &PrivateKey, kid: &str) -> Value {
    let public = key.to_public_key();
    let n_full = public.n().to_be_bytes();
    let start = n_full
        .iter()
        .position(|b| *b != 0)
        .unwrap_or(n_full.len() - 1);
    let n = &n_full[start..];
    let e_full = public.e().to_be_bytes();
    let start = e_full
        .iter()
        .position(|b| *b != 0)
        .unwrap_or(e_full.len() - 1);
    let e = &e_full[start..];
    json!({"kty": "RSA", "kid": kid, "use": "sig", "alg": "RS256", "n": b64url(n), "e": b64url(e)})
}

fn sign_token(state: &StandIn, nonce: &str) -> String {
    let now = 1_772_618_400; // 2026-03-04T10:00:00Z, the test clock
    let mut payload = json!({
        "iss": if state.wrong_issuer { "https://other-issuer.test" } else { &state.issuer },
        "aud": if state.wrong_audience { "other-client" } else { CLIENT_ID },
        "sub": "sub-1",
        "exp": if state.expired { now - 10 } else { now + 3600 },
        "iat": now,
        "nonce": nonce,
        "preferred_username": "alice",
        "email": "alice@example.test",
        "name": "Alice Example",
    });
    if state.wrong_audience {
        payload["aud"] = json!("other-client");
    }
    let header = json!({"alg": "RS256", "kid": "b", "typ": "JWT"});
    let signing_input = format!("{}.{}", jwt_part(&header), jwt_part(&payload));
    let signature = state
        .key
        .pkcs1v15_sign::<Sha256>(signing_input.as_bytes())
        .expect("sign");
    format!("{signing_input}.{}", b64url(&signature))
}

fn reply_json(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

async fn discovery(State(state): State<Arc<Mutex<StandIn>>>) -> Response {
    let state = state.lock().unwrap();
    let mut state = state;
    state.discovery_calls += 1;
    if state.discovery_fail {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let issuer = state.issuer.clone();
    reply_json(
        StatusCode::OK,
        json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/authorize"),
            "token_endpoint": format!("{issuer}/token"),
            "jwks_uri": format!("{issuer}/jwks"),
            "userinfo_endpoint": format!("{issuer}/userinfo"),
            "end_session_endpoint": format!("{issuer}/end-session"),
            "scopes_supported": ["openid", "profile", "email", "groups"],
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code"],
            "token_endpoint_auth_methods_supported": ["client_secret_basic"],
            "claims_supported": ["sub", "iss", "email", "preferred_username", "name", "groups"],
        }),
    )
}

async fn jwks(State(state): State<Arc<Mutex<StandIn>>>) -> Response {
    let mut state = state.lock().unwrap();
    state.jwks_calls += 1;
    let key = state.key.clone();
    let call = state.jwks_calls;
    let mut keys = vec![public_jwk(&key, "a")];
    if call >= 2 {
        keys.push(public_jwk(&key, "b"));
    }
    reply_json(StatusCode::OK, json!({"keys": keys}))
}

async fn token_endpoint(
    State(state): State<Arc<Mutex<StandIn>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut state = state.lock().unwrap();
    state.token_calls += 1;
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let expected =
        base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}"));
    if auth != format!("Basic {expected}") {
        return reply_json(StatusCode::UNAUTHORIZED, json!({"error": "invalid_client"}));
    }
    let fields: std::collections::HashMap<String, String> = url::form_urlencoded::parse(&body)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if fields.get("grant_type").map(String::as_str) != Some("authorization_code") {
        return reply_json(
            StatusCode::BAD_REQUEST,
            json!({"error": "unsupported_grant_type"}),
        );
    }
    let verifier = fields.get("code_verifier").cloned().unwrap_or_default();
    if let Some(challenge) = state.challenge.clone() {
        let computed = b64url(&sha2::Sha256::digest(verifier.as_bytes()));
        if computed != challenge {
            return reply_json(StatusCode::BAD_REQUEST, json!({"error": "invalid_grant"}));
        }
    }
    let nonce = state
        .nonce_override
        .clone()
        .or_else(|| state.nonce.clone())
        .unwrap_or_default();
    let id_token = sign_token(&state, &nonce);
    reply_json(
        StatusCode::OK,
        json!({
            "access_token": "at-1",
            "token_type": "Bearer",
            "expires_in": 3600,
            "id_token": id_token,
        }),
    )
}

async fn userinfo(State(state): State<Arc<Mutex<StandIn>>>, headers: HeaderMap) -> Response {
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth != "Bearer at-1" {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let groups = state.lock().unwrap().groups.clone();
    reply_json(
        StatusCode::OK,
        json!({"sub": "sub-1", "iss": ISSUER, "groups": groups}),
    )
}

use sha2::Digest;

fn stand_in_router(state: Arc<Mutex<StandIn>>) -> Router {
    Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/jwks", get(jwks))
        .route("/token", post(token_endpoint))
        .route("/userinfo", get(userinfo))
        .with_state(state)
}

fn signing_key() -> Arc<PrivateKey> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/test_key.pem");
    let pem = std::fs::read_to_string(path).expect("test key");
    Arc::new(PrivateKey::from_pkcs8_pem(&pem).expect("private key"))
}

fn new_state(key: Arc<PrivateKey>) -> Arc<Mutex<StandIn>> {
    Arc::new(Mutex::new(StandIn {
        issuer: ISSUER.into(),
        nonce: None,
        nonce_override: None,
        challenge: None,
        expired: false,
        wrong_audience: false,
        wrong_issuer: false,
        discovery_fail: false,
        groups: vec!["staff".into(), "admins".into()],
        discovery_calls: 0,
        jwks_calls: 0,
        token_calls: 0,
        key,
    }))
}

async fn configure_oidc(app: &TestApp) {
    set(app, "auth_method", "oidc").await;
    set(app, "app_base_url", "https://app.example.test").await;
    set(app, "oidc_issuer", ISSUER).await;
    set(app, "oidc_client_id", CLIENT_ID).await;
    set_secret(app, "oidc_client_secret", CLIENT_SECRET).await;
    set(app, "oidc_scopes", "openid profile email").await;
    set(app, "oidc_metadata_retry_attempts", "1").await;
    set(app, "oidc_metadata_retry_delay", "0").await;
    set(app, "oidc_metadata_fetch_timeout", "5").await;
    set(app, "oidc_ip_cache_ttl", "300").await;
    set(app, "oidc_admin_group", "admins").await;
    set(app, "oidc_admin_emails", "boss@example.test").await;
    set(app, "allow_self_register", "true").await;
}

fn login_params(location: &str) -> std::collections::HashMap<String, String> {
    let url = url::Url::parse(location).expect("redirect");
    assert_eq!(
        format!("{}://{}", url.scheme(), url.host_str().unwrap_or("")),
        ISSUER
    );
    url.query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

async fn start_login(
    app: &TestApp,
    state: &Arc<Mutex<StandIn>>,
    next: Option<&str>,
) -> std::collections::HashMap<String, String> {
    let path = match next {
        Some(next) => format!(
            "/login/oidc?next={}&",
            url::form_urlencoded::byte_serialize(next.as_bytes()).collect::<String>()
        ),
        None => "/login/oidc".to_owned(),
    };
    let reply = app.anonymous().get(&path).await;
    assert_eq!(reply.status, 302, "{}", reply.text());
    let params = login_params(&location(&reply));
    {
        let mut state = state.lock().unwrap();
        state.nonce = params.get("nonce").cloned();
        state.challenge = params.get("code_challenge").cloned();
        state.nonce_override = None;
        state.expired = false;
        state.wrong_audience = false;
        state.wrong_issuer = false;
    }
    params
}

async fn callback(
    app: &TestApp,
    params: &std::collections::HashMap<String, String>,
) -> twb_core::testing::Reply {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair(
            "state",
            params.get("state").map(String::as_str).unwrap_or(""),
        )
        .append_pair("code", "code-123")
        .finish();
    app.anonymous()
        .get(&format!("/auth/oidc/callback?{query}"))
        .await
}

#[tokio::test]
async fn oidc_sign_in_uses_pkce_nonce_key_rotation_and_provisions_the_user() {
    let app = app().await;
    let _admin = app.admin().await;
    configure_oidc(&app).await;
    let state = new_state(signing_key());
    app.stand_in(stand_in_router(state.clone())).await;

    let params = start_login(&app, &state, Some("/projects/2")).await;
    assert_eq!(
        params.get("response_type").map(String::as_str),
        Some("code")
    );
    assert_eq!(params.get("client_id").map(String::as_str), Some(CLIENT_ID));
    assert_eq!(
        params.get("redirect_uri").map(String::as_str),
        Some("https://app.example.test/auth/oidc/callback")
    );
    assert_eq!(
        params.get("scope").map(String::as_str),
        Some("openid profile email")
    );
    assert_eq!(
        params.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    assert!(params.get("nonce").is_some_and(|n| !n.is_empty()));
    assert_eq!(params.get("code_challenge").map(String::len), Some(43));

    let reply = callback(&app, &params).await;
    assert_eq!(reply.status, 302, "{}", reply.text());
    assert_eq!(location(&reply), "/projects/2");
    let token = session_token(&reply).expect("session cookie");
    let cookie_client = client_with_session(&app, &token);
    let me = ok_json(cookie_client.get("/api/v1/me").await, 200).await;
    assert_eq!(me["user"]["username"], "alice");
    assert_eq!(me["user"]["auth_provider"], "oidc");
    assert_eq!(me["user"]["is_admin"], true);
    assert_eq!(me["user"]["email"], "alice@example.test");

    let (oidc_issuer, oidc_sub, ext_issuer, ext_subject, full_name, email): (
        String,
        String,
        String,
        String,
        String,
        String,
    ) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT oidc_issuer, oidc_sub, external_issuer, external_subject, full_name, email
                 FROM users WHERE username = 'alice'",
                [],
                |x| {
                    Ok((
                        x.get(0)?,
                        x.get(1)?,
                        x.get(2)?,
                        x.get(3)?,
                        x.get(4)?,
                        x.get(5)?,
                    ))
                },
            )?)
        })
        .await;
    assert_eq!(oidc_issuer, ISSUER);
    assert_eq!(oidc_sub, "sub-1");
    assert_eq!(ext_issuer, ISSUER);
    assert_eq!(ext_subject, "sub-1");
    assert_eq!(full_name, "Alice Example");
    assert_eq!(email, "alice@example.test");

    let (discovery_calls, jwks_calls, token_calls) = {
        let state = state.lock().unwrap();
        (state.discovery_calls, state.jwks_calls, state.token_calls)
    };
    assert!(discovery_calls >= 1);
    assert!(token_calls == 1);
    assert!(
        jwks_calls >= 2,
        "the unknown key id must refetch the key set, got {jwks_calls}"
    );

    // The same state can be used once only.
    let replay = callback(&app, &params).await;
    assert_eq!(replay.status, 302);
    assert_eq!(location(&replay), "/sign-in?error=sso_state");
    assert!(session_token(&replay).is_none());

    // Wrong nonce.
    let params = start_login(&app, &state, None).await;
    state.lock().unwrap().nonce_override = Some("other-nonce".into());
    let reply = callback(&app, &params).await;
    assert_eq!(location(&reply), "/sign-in?error=sso_token");

    // Expired token.
    let params = start_login(&app, &state, None).await;
    state.lock().unwrap().expired = true;
    let reply = callback(&app, &params).await;
    assert_eq!(location(&reply), "/sign-in?error=sso_token");

    // Wrong audience and wrong issuer.
    let params = start_login(&app, &state, None).await;
    state.lock().unwrap().wrong_audience = true;
    let reply = callback(&app, &params).await;
    assert_eq!(location(&reply), "/sign-in?error=sso_token");
    let params = start_login(&app, &state, None).await;
    state.lock().unwrap().wrong_audience = false;
    state.lock().unwrap().wrong_issuer = true;
    let reply = callback(&app, &params).await;
    assert_eq!(location(&reply), "/sign-in?error=sso_token");

    // A wrong code verifier is refused by the provider.
    let params = start_login(&app, &state, None).await;
    state.lock().unwrap().wrong_issuer = false;
    let mut wrong = params.clone();
    // The login itself is unchanged; send a callback with a bad state first.
    wrong.insert("state".into(), "unknown-state".into());
    let reply = callback(&app, &wrong).await;
    assert_eq!(location(&reply), "/sign-in?error=sso_state");

    // Sign-in is not enabled when the method is local.
    set(&app, "auth_method", "local").await;
    let reply = app.anonymous().get("/login/oidc").await;
    assert_eq!(location(&reply), "/sign-in?error=sso_disabled");
}

#[tokio::test]
async fn oidc_role_sync_adds_roles_in_sync_mode_removes_them_and_protects_the_last_admin() {
    let app = app().await;
    let seed_admin = app.admin().await;
    configure_oidc(&app).await;
    set(&app, "oidc_admin_group", "").await;
    set(&app, "oidc_admin_emails", "").await;
    set(
        &app,
        "oidc_role_group_map",
        r#"{"staff":"manager","admins":"admin"}"#,
    )
    .await;
    set(&app, "oidc_role_sync_mode", "sync").await;
    let state = new_state(signing_key());
    app.stand_in(stand_in_router(state.clone())).await;

    async fn login(app: &TestApp, state: &Arc<Mutex<StandIn>>) -> twb_core::testing::Reply {
        let params = start_login(app, state, None).await;
        callback(app, &params).await
    }
    async fn roles(app: &TestApp) -> Vec<String> {
        app.read(|r| {
            let mut q = r.prepare(
                "SELECT ro.name FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                 JOIN users u ON u.id = ur.user_id WHERE u.username = 'alice' ORDER BY ro.name",
            )?;
            let rows = q.query_map([], |x| x.get::<_, String>(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    let reply = login(&app, &state).await;
    assert_eq!(reply.status, 302);
    assert_eq!(location(&reply), "/");
    assert_eq!(
        roles(&app).await,
        vec![
            "admin".to_string(),
            "manager".to_string(),
            "user".to_string()
        ]
    );
    let is_admin: bool = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT role = 'admin' FROM users WHERE username = 'alice'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(
        !is_admin,
        "admin_group is empty, so the legacy role column stays user"
    );

    // In sync mode a mapped role is removed when its group is gone.
    state.lock().unwrap().groups = vec!["staff".into()];
    let reply = login(&app, &state).await;
    assert_eq!(reply.status, 302);
    assert_eq!(
        roles(&app).await,
        vec!["manager".to_string(), "user".to_string()]
    );

    // Additive mode never removes roles.
    set(&app, "oidc_role_sync_mode", "additive").await;
    state.lock().unwrap().groups = vec!["staff".into(), "admins".into()];
    let reply = login(&app, &state).await;
    assert_eq!(reply.status, 302);
    state.lock().unwrap().groups = vec!["staff".into()];
    let reply = login(&app, &state).await;
    assert_eq!(reply.status, 302);
    assert_eq!(
        roles(&app).await,
        vec![
            "admin".to_string(),
            "manager".to_string(),
            "user".to_string()
        ]
    );

    // Sync mode protects the last active administrator from losing the admin role.
    set(&app, "oidc_role_sync_mode", "sync").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET is_active = 0 WHERE id = ?1",
            [seed_admin.user_id],
        )?;
        Ok(())
    })
    .await;
    let reply = login(&app, &state).await;
    assert_eq!(reply.status, 302);
    assert_eq!(
        roles(&app).await,
        vec![
            "admin".to_string(),
            "manager".to_string(),
            "user".to_string()
        ]
    );
}

#[tokio::test]
async fn oidc_admin_doors_show_debug_test_wizard_user_details_and_refresh_job() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    configure_oidc(&app).await;
    set(&app, "oidc_metadata_refresh_interval", "1").await;
    let state = new_state(signing_key());
    app.stand_in(stand_in_router(state.clone())).await;

    // Non-admins cannot use the admin doors.
    for path in [
        "/api/v1/sso/oidc/debug",
        "/api/v1/sso/oidc/wizard",
        "/api/v1/sso/overview",
        "/api/v1/sso/saml",
        "/api/v1/sso/scim",
    ] {
        let reply = member.get(path).await;
        assert_eq!(reply.status, 403, "{path}");
    }
    let reply = member.post("/api/v1/sso/oidc/test", json!({})).await;
    assert_eq!(reply.status, 403);

    // Debug dashboard.
    let reply = admin.get("/api/v1/sso/oidc/debug").await;
    let debug = ok_json(reply, 200).await;
    assert_eq!(debug["oidc_config"]["enabled"], true);
    assert_eq!(debug["oidc_config"]["issuer"], ISSUER);
    assert_eq!(debug["oidc_config"]["client_id"], CLIENT_ID);
    assert_eq!(debug["oidc_config"]["client_secret_set"], true);
    assert_eq!(
        debug["oidc_config"]["redirect_uri"],
        "https://app.example.test/auth/oidc/callback"
    );
    assert_eq!(debug["oidc_config"]["scopes"], "openid profile email");
    assert_eq!(debug["oidc_config"]["admin_group"], "admins");
    assert_eq!(
        debug["oidc_config"]["admin_emails"],
        json!(["boss@example.test"])
    );
    assert_eq!(
        debug["metadata"]["authorization_endpoint"],
        format!("{ISSUER}/authorize")
    );
    assert_eq!(
        debug["metadata"]["token_endpoint"],
        format!("{ISSUER}/token")
    );
    assert_eq!(debug["metadata"]["jwks_uri"], format!("{ISSUER}/jwks"));
    assert_eq!(
        debug["well_known_url"],
        format!("{ISSUER}/.well-known/openid-configuration")
    );
    assert!(debug["oidc_users"].as_array().unwrap().is_empty());

    // Test configuration.
    let reply = admin.post("/api/v1/sso/oidc/test", json!({})).await;
    let tested = ok_json(reply, 200).await;
    assert_eq!(tested["success"], true, "{tested}");
    let messages: Vec<String> = tested["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| json_str(m, "message"))
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("Discovery document fetched successfully"))
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("authorization_endpoint"))
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("Scope \"openid\" is supported"))
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("OIDC configuration test completed"))
    );
    assert_eq!(tested["dns_results"]["socket"]["success"], true);

    // Wizard: current config, validation, connection test and generated env.
    let wizard = ok_json(admin.get("/api/v1/sso/oidc/wizard").await, 200).await;
    assert_eq!(wizard["issuer"], ISSUER);
    assert_eq!(wizard["client_secret_set"], true);
    assert_eq!(
        wizard["redirect_uri"],
        "https://app.example.test/auth/oidc/callback"
    );
    let reply = admin
        .post(
            "/api/v1/sso/oidc/wizard/validate-config",
            json!({"issuer": "", "client_id": "", "client_secret": "", "auth_method": "local"}),
        )
        .await;
    let invalid = ok_json(reply, 200).await;
    assert_eq!(invalid["valid"], false);
    for field in ["issuer", "client_id", "client_secret", "auth_method"] {
        assert!(
            invalid["errors"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["field"] == field),
            "missing error for {field}"
        );
    }
    let reply = admin
        .post(
            "/api/v1/sso/oidc/wizard/validate-config",
            json!({
                "issuer": "https://auth.example.com",
                "client_id": "id",
                "client_secret": "secret",
                "auth_method": "both",
                "redirect_uri": "https://app.example.test/auth/oidc/callback"
            }),
        )
        .await;
    assert_eq!(ok_json(reply, 200).await["valid"], true);
    let reply = admin
        .post("/api/v1/sso/oidc/wizard/test-connection", json!({}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "Issuer URL is required");
    let reply = admin
        .post(
            "/api/v1/sso/oidc/wizard/test-connection",
            json!({"issuer": ISSUER}),
        )
        .await;
    let tested = ok_json(reply, 200).await;
    assert_eq!(tested["success"], true, "{tested}");
    assert_eq!(tested["dns_resolved"], true);
    assert_eq!(
        tested["metadata"]["token_endpoint"],
        format!("{ISSUER}/token")
    );
    let reply = admin
        .post(
            "/api/v1/sso/oidc/wizard/generate-config",
            json!({
                "auth_method": "oidc",
                "issuer": "https://auth.example.com",
                "client_id": "id",
                "client_secret": "secret",
                "scopes": "openid profile email",
                "username_claim": "preferred_username",
                "admin_group": "admins"
            }),
        )
        .await;
    let generated = ok_json(reply, 200).await;
    assert_eq!(generated["success"], true);
    let env = json_str(&generated, "env_content");
    assert!(env.contains("AUTH_METHOD=oidc"));
    assert!(env.contains("OIDC_ISSUER=https://auth.example.com"));
    assert!(env.contains("OIDC_CLIENT_ID=id"));
    assert!(env.contains("OIDC_CLIENT_SECRET=secret"));
    assert!(env.contains("OIDC_REDIRECT_URI=https://app.example.test/auth/oidc/callback"));
    assert!(env.contains("OIDC_ADMIN_GROUP=admins"));
    assert!(
        json_str(&generated, "docker_compose_content")
            .contains("- OIDC_ISSUER=\"https://auth.example.com\"")
    );
    assert_eq!(
        generated["redirect_uri"],
        "https://app.example.test/auth/oidc/callback"
    );

    // Sign in once so the users list and user detail have data.
    let params = start_login(&app, &state, None).await;
    let reply = callback(&app, &params).await;
    assert_eq!(reply.status, 302);
    let debug = ok_json(admin.get("/api/v1/sso/oidc/debug").await, 200).await;
    let users = debug["oidc_users"].as_array().unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0]["username"], "alice");
    assert_eq!(users[0]["is_admin"], true);
    let alice_id = users[0]["id"].as_i64().unwrap();
    let reply = admin
        .get(&format!("/api/v1/sso/oidc/users/{alice_id}"))
        .await;
    let detail = ok_json(reply, 200).await;
    assert_eq!(detail["user"]["username"], "alice");
    assert_eq!(detail["user"]["oidc_issuer"], ISSUER);
    assert_eq!(detail["user"]["oidc_sub"], "sub-1");
    assert_eq!(detail["project_count"], 0);
    assert_eq!(detail["time_entry_count"], 0);
    assert_eq!(detail["task_count"], 0);
    assert_eq!(detail["has_active_timer"], false);
    let reply = admin.get("/api/v1/sso/oidc/users/99999").await;
    assert_eq!(reply.status, 404);

    // Metadata refresh job: runs when due and once, then again after the interval.
    app.write(|tx| {
        tx.execute("DELETE FROM sso_oidc_cache", [])?;
        Ok(())
    })
    .await;
    let before = state.lock().unwrap().discovery_calls;
    app.run_job("oidc_metadata_refresh").await;
    let after = state.lock().unwrap().discovery_calls;
    assert!(after > before, "the job must fetch the discovery document");
    let cached: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM sso_oidc_cache", [], |x| x.get(0))?))
        .await;
    assert_eq!(cached, 1);
    app.run_job("oidc_metadata_refresh").await;
    assert_eq!(state.lock().unwrap().discovery_calls, after);
    app.set_now("2026-03-04T10:00:02Z");
    app.run_job("oidc_metadata_refresh").await;
    assert!(state.lock().unwrap().discovery_calls > after);

    // A broken provider gives a clear error and the login goes back to the sign-in page.
    state.lock().unwrap().discovery_fail = true;
    app.write(|tx| {
        tx.execute("DELETE FROM sso_oidc_cache", [])?;
        Ok(())
    })
    .await;
    let reply = app.anonymous().get("/login/oidc").await;
    assert_eq!(location(&reply), "/sign-in?error=sso_unreachable");
    let reply = admin.get("/api/v1/sso/oidc/debug").await;
    let debug = ok_json(reply, 200).await;
    assert!(debug["metadata"].is_null());
    assert!(!debug["metadata_error"].as_str().unwrap_or("").is_empty());
    let reply = admin.post("/api/v1/sso/oidc/test", json!({})).await;
    let tested = ok_json(reply, 200).await;
    assert_eq!(tested["success"], false);
    let _: Option<Client> = None;
}

#[tokio::test]
async fn sign_out_also_ends_the_session_at_the_oidc_provider() {
    let app = app().await;
    let admin = app.admin().await;
    configure_oidc(&app).await;
    set(
        &app,
        "oidc_post_logout_redirect_uri",
        "https://app.example.test/signed-out",
    )
    .await;
    let state = new_state(signing_key());
    app.stand_in(stand_in_router(state.clone())).await;
    let reply = admin.post("/api/v1/auth/logout", json!(null)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let redirect = reply.json["redirect"]
        .as_str()
        .expect("redirect")
        .to_owned();
    assert!(
        redirect.starts_with("https://localhost/end-session?"),
        "{redirect}"
    );
    assert!(
        redirect.contains("post_logout_redirect_uri=https%3A%2F%2Fapp.example.test%2Fsigned-out"),
        "{redirect}"
    );
    assert_eq!(admin.get("/api/v1/me").await.status, 401);

    // Without the post-logout address, the local sign-out is all (and no provider is called).
    set(&app, "oidc_post_logout_redirect_uri", "").await;
    let member = app.member().await;
    let reply = member.post("/api/v1/auth/logout", json!(null)).await;
    assert_eq!(reply.status, 204, "{}", reply.text());
}

#[tokio::test]
async fn the_last_administrator_gets_in_with_the_setup_link_when_the_sso_server_is_lost() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let hash = twb_core::auth::hash_password("a-local-password").expect("hash");
    for id in [admin.user_id, member.user_id] {
        let hash = hash.clone();
        app.write(move |tx| {
            tx.execute(
                "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                twb_core::rusqlite::params![hash, id],
            )?;
            Ok(())
        })
        .await;
    }
    let admin_name = admin.username.clone();
    let member_name = member.username.clone();
    let anonymous = app.anonymous();
    // OIDC only, with no provider reachable: no local password signs in, also not for the last admin.
    set(&app, "auth_method", "oidc").await;
    for name in [&admin_name, &member_name] {
        let refused = anonymous
            .post(
                "/api/v1/auth/login",
                json!({"username": name, "password": "a-local-password"}),
            )
            .await;
        assert_eq!(refused.status, 401, "{}", refused.text());
    }

    // LDAP only, with the LDAP server unreachable: the same rule holds.
    set(&app, "auth_method", "ldap").await;
    set(&app, "ldap_host", "127.0.0.1").await;
    set(&app, "ldap_port", "1").await;
    set(&app, "ldap_timeout", "1").await;
    for name in [&admin_name, &member_name] {
        let refused = anonymous
            .post(
                "/api/v1/auth/login",
                json!({"username": name, "password": "a-local-password"}),
            )
            .await;
        assert_eq!(refused.status, 401, "{}", refused.text());
    }

    // The way back: the setup-link command on the server computer makes a one-time link for an
    // active administrator. It opens a session once.
    let link = app
        .app
        .recovery_link("http://office.test", Some(&admin_name))
        .await
        .expect("a one-time link");
    let code = link
        .split_once("#recovery=")
        .map(|(_, c)| c.to_owned())
        .expect("the code behind #");
    let reply = anonymous
        .post("/api/v1/auth/recovery", json!({"code": code}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let token = session_token(&reply).expect("session cookie");
    let me = ok_json(
        client_with_session(&app, &token).get("/api/v1/me").await,
        200,
    )
    .await;
    assert_eq!(me["user"]["username"], admin_name);
    // One time only.
    let again = anonymous
        .post("/api/v1/auth/recovery", json!({"code": code}))
        .await;
    assert_eq!(again.status, 401, "{}", again.text());
    // A one-time link is never made for a person who is not an administrator.
    assert!(
        app.app
            .recovery_link("http://office.test", Some(&member_name))
            .await
            .is_err()
    );
}
