//! OAuth 2.0 authorization server: code + PKCE, refresh, revoke, dynamic registration, application API.

mod common;

use base64::Engine;
use common::*;
use twb_core::serde_json::{Value, json};

const REDIRECT: &str = "https://client.example/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

async fn confidential_app(admin: &twb_core::testing::Client) -> (Value, String, String) {
    let app = new_oauth_app(
        admin,
        json!({
            "name": "Test App",
            "description": "A test client",
            "redirect_uris": [REDIRECT],
            "allowed_scopes": "read:projects,read:users,write:time_entries",
            "is_confidential": true,
        }),
    )
    .await;
    let client_id = json_str(&app, "client_id");
    let secret = json_str(&app, "client_secret");
    (app, client_id, secret)
}

async fn consent(
    member: &twb_core::testing::Client,
    client_id: &str,
    scope: &str,
    state: &str,
    challenge: &str,
) -> twb_core::testing::Reply {
    post_form(
        member,
        "/oauth/authorize",
        &[
            ("decision", "approve"),
            ("client_id", client_id),
            ("redirect_uri", REDIRECT),
            ("scope", scope),
            ("state", state),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await
}

fn code_from(location: &str) -> (String, String) {
    let url = url::Url::parse(location).expect("redirect url");
    let mut code = String::new();
    let mut state = String::new();
    for (key, value) in url.query_pairs() {
        if key == "code" {
            code = value.to_string();
        } else if key == "state" {
            state = value.to_string();
        }
    }
    assert!(location.starts_with(REDIRECT), "location {location}");
    (code, state)
}

#[tokio::test]
async fn oauth_code_pkce_flow_issues_tokens_refreshes_and_revokes() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (_, client_id, secret) = confidential_app(&admin).await;
    let basic = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        format!("{client_id}:{secret}"),
    );
    let (_, challenge) = pkce_pair(VERIFIER);

    // Consent screen information.
    let info = member
        .get(&format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={}&response_type=code&scope=read:projects%20read:users%20write:time_entries&state=xyz&code_challenge={challenge}&code_challenge_method=S256",
            url::form_urlencoded::byte_serialize(REDIRECT.as_bytes()).collect::<String>()
        ))
        .await;
    let info = ok_json(info, 200).await;
    assert_eq!(info["scope"], "read:projects,read:users,write:time_entries");
    assert_eq!(
        info["scope_list"],
        json!(["read:projects", "read:users", "write:time_entries"])
    );
    assert_eq!(info["application"]["name"], "Test App");
    assert_eq!(info["state"], "xyz");

    // Missing PKCE and wrong method are refused.
    let reply = member
        .get(&format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={}&response_type=code",
            url::form_urlencoded::byte_serialize(REDIRECT.as_bytes()).collect::<String>()
        ))
        .await;
    assert_eq!(reply.status, 400);
    let reply = member
        .get(&format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={}&response_type=code&code_challenge={challenge}&code_challenge_method=plain",
            url::form_urlencoded::byte_serialize(REDIRECT.as_bytes()).collect::<String>()
        ))
        .await;
    assert_eq!(reply.status, 400);
    let reply = member
        .get(&format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri=https://other.example/cb&response_type=code&code_challenge={challenge}"
        ))
        .await;
    assert_eq!(reply.status, 400);

    // Approve: a redirect with code and state.
    let reply = consent(
        &member,
        &client_id,
        "read:projects read:users write:time_entries",
        "xyz",
        &challenge,
    )
    .await;
    assert_eq!(reply.status, 302, "{}", reply.text());
    let (code, state) = code_from(&location(&reply));
    assert_eq!(state, "xyz");
    assert!(!code.is_empty());

    // Wrong verifier: invalid_grant with the old description, code stays usable.
    let reply = post_form_with_basic(
        &app.anonymous(),
        "/oauth/token",
        &basic,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", "wrong-verifier"),
        ],
    )
    .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "invalid_grant");
    assert_eq!(reply.json["error_description"], "PKCE verification failed");

    // Right verifier: tokens.
    let reply = post_form_with_basic(
        &app.anonymous(),
        "/oauth/token",
        &basic,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ],
    )
    .await;
    let tokens = ok_json(reply, 200).await;
    let access = json_str(&tokens, "access_token");
    let refresh = json_str(&tokens, "refresh_token");
    assert!(access.starts_with("tto_"), "{access}");
    assert!(refresh.starts_with("ttr_"), "{refresh}");
    assert_eq!(tokens["token_type"], "Bearer");
    assert_eq!(tokens["expires_in"], 3600);
    assert_eq!(
        tokens["scope"],
        "read:projects read:users write:time_entries"
    );

    // The access token works as an API bearer token in the base.
    let me = app
        .anonymous()
        .with_header("authorization", format!("Bearer {access}"))
        .get("/api/v1/users/me")
        .await;
    let me = ok_json(me, 200).await;
    assert_eq!(me["user"]["id"], member.user_id);

    // A code is single use.
    let reply = post_form_with_basic(
        &app.anonymous(),
        "/oauth/token",
        &basic,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ],
    )
    .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "invalid_grant");

    // Wrong client secret.
    let other_basic =
        base64::engine::general_purpose::STANDARD.encode(format!("{client_id}:wrong"));
    let reply = post_form_with_basic(
        &app.anonymous(),
        "/oauth/token",
        &other_basic,
        &[
            ("grant_type", "authorization_code"),
            ("code", "code"),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ],
    )
    .await;
    assert_eq!(reply.status, 401);
    assert_eq!(reply.json["error"], "invalid_client");

    // Refresh rotates: old token and old refresh token are revoked.
    let reply = app
        .anonymous()
        .post(
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "refresh_token": refresh,
                "client_id": client_id,
                "client_secret": secret,
            }),
        )
        .await;
    let refreshed = ok_json(reply, 200).await;
    let new_access = json_str(&refreshed, "access_token");
    let new_refresh = json_str(&refreshed, "refresh_token");
    assert_ne!(new_access, access);
    assert_ne!(new_refresh, refresh);
    let reply = app
        .anonymous()
        .with_header("authorization", format!("Bearer {access}"))
        .get("/api/v1/users/me")
        .await;
    assert_eq!(reply.status, 401, "old access token must be revoked");
    let reply = app
        .anonymous()
        .post(
            "/oauth/token",
            json!({"grant_type": "refresh_token", "refresh_token": refresh, "client_id": client_id, "client_secret": secret}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "invalid_grant");

    // Revoke always answers 200 and ends the token.
    let reply = app
        .anonymous()
        .post(
            "/oauth/revoke",
            json!({"token": new_access, "client_id": client_id, "client_secret": secret}),
        )
        .await;
    assert_eq!(reply.status, 200);
    assert!(reply.body.is_empty());
    let reply = app
        .anonymous()
        .with_header("authorization", format!("Bearer {new_access}"))
        .get("/api/v1/users/me")
        .await;
    assert_eq!(reply.status, 401);
    let reply = app
        .anonymous()
        .post("/oauth/revoke", json!({"token": "tto_unknown"}))
        .await;
    assert_eq!(reply.status, 200);

    // Unsupported grant type.
    let reply = app
        .anonymous()
        .post(
            "/oauth/token",
            json!({"grant_type": "password", "client_id": client_id, "client_secret": secret}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "unsupported_grant_type");
}

#[tokio::test]
async fn oauth_deny_and_scope_capping_follow_the_old_rules() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (_, client_id, _) = confidential_app(&admin).await;
    let (_, challenge) = pkce_pair(VERIFIER);

    // Deny returns access_denied with the state.
    let reply = post_form(
        &member,
        "/oauth/authorize",
        &[
            ("decision", "deny"),
            ("client_id", &client_id),
            ("redirect_uri", REDIRECT),
            ("scope", "read:projects"),
            ("state", "s1"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;
    assert_eq!(reply.status, 302);
    assert!(location(&reply).starts_with(REDIRECT));
    assert!(location(&reply).contains("error=access_denied"));
    assert!(location(&reply).contains("state=s1"));

    // A non-admin never gets admin-tier scopes; if nothing is left it is refused.
    let info = member
        .get(&format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={}&response_type=code&scope=admin:all&code_challenge={challenge}",
            url::form_urlencoded::byte_serialize(REDIRECT.as_bytes()).collect::<String>()
        ))
        .await;
    // admin:all is not in the application's allowed scopes at all -> empty.
    let info = ok_json(info, 200).await;
    assert_eq!(info["scope"], "");
    let reply = consent(&member, &client_id, "admin:all", "s", &challenge).await;
    assert_eq!(reply.status, 400);

    // The admin may request only what the application allows.
    let reply = consent(&admin, &client_id, "read:projects", "s2", &challenge).await;
    assert_eq!(reply.status, 302);
    let (code, _) = code_from(&location(&reply));
    assert!(!code.is_empty());

    // JSON clients get redirect_to instead of a 302.
    let reply = member
        .clone()
        .with_header("accept", "application/json")
        .post(
            "/oauth/authorize",
            json!({
                "decision": "approve",
                "client_id": client_id,
                "redirect_uri": REDIRECT,
                "scope": "read:projects",
                "state": "j1",
                "code_challenge": challenge,
                "code_challenge_method": "S256"
            }),
        )
        .await;
    let reply = ok_json(reply, 200).await;
    assert!(json_str(&reply, "redirect_to").starts_with(REDIRECT));

    // A signed-in person who is not the admin may not list applications.
    let reply = member.get("/api/v1/oauth/applications").await;
    assert_eq!(reply.status, 403);
    let key = app.api_key(&admin, &["admin:all"]).await;
    let list = key.get("/api/v1/oauth/applications").await;
    let list = ok_json(list, 200).await;
    assert_eq!(list["applications"].as_array().map(Vec::len), Some(1));
    assert!(list["applications"][0].get("client_secret_hash").is_none());
    let bad_key = app.api_key(&admin, &["read:users"]).await;
    let reply = bad_key
        .post("/api/v1/oauth/applications", json!({"name": "X"}))
        .await;
    assert_eq!(reply.status, 403);
}

#[tokio::test]
async fn oauth_admin_can_rotate_and_delete_applications() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let (created, client_id, first_secret) = confidential_app(&admin).await;
    let id = created["id"].as_i64().expect("id");

    let reply = member
        .post(
            &format!("/api/v1/oauth/applications/{id}/rotate"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 403);

    let rotated = admin
        .post(
            &format!("/api/v1/oauth/applications/{id}/rotate"),
            json!({}),
        )
        .await;
    let rotated = ok_json(rotated, 200).await;
    let second_secret = json_str(&rotated, "client_secret");
    assert!(!second_secret.is_empty());
    assert_ne!(second_secret, first_secret);
    assert_eq!(rotated["application"]["client_id"], client_id);

    // The new secret opens the token endpoint; the old one does not.
    let (_, challenge) = pkce_pair(VERIFIER);
    let reply = consent(&member, &client_id, "read:projects", "s", &challenge).await;
    let (code, _) = code_from(&location(&reply));
    let old_basic =
        base64::engine::general_purpose::STANDARD.encode(format!("{client_id}:{first_secret}"));
    let reply = post_form_with_basic(
        &app.anonymous(),
        "/oauth/token",
        &old_basic,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ],
    )
    .await;
    assert_eq!(reply.status, 401);

    let reply = admin
        .delete(&format!("/api/v1/oauth/applications/{id}"))
        .await;
    assert_eq!(reply.status, 204);
    let list = ok_json(admin.get("/api/v1/oauth/applications").await, 200).await;
    assert_eq!(list["applications"].as_array().map(Vec::len), Some(0));
}

#[tokio::test]
async fn oauth_dynamic_registration_is_limited_and_metadata_is_published() {
    let app = app().await;
    let admin = app.admin().await;
    set(&app, "app_base_url", "https://office.example.test").await;
    let anonymous = app.anonymous();

    // Well-known documents.
    let meta = ok_json(
        anonymous
            .get("/.well-known/oauth-authorization-server")
            .await,
        200,
    )
    .await;
    assert_eq!(meta["issuer"], "https://office.example.test");
    assert_eq!(
        meta["authorization_endpoint"],
        "https://office.example.test/oauth/authorize"
    );
    assert_eq!(
        meta["token_endpoint"],
        "https://office.example.test/oauth/token"
    );
    assert_eq!(
        meta["revocation_endpoint"],
        "https://office.example.test/oauth/revoke"
    );
    assert_eq!(
        meta["registration_endpoint"],
        "https://office.example.test/oauth/register"
    );
    assert_eq!(meta["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(
        meta["grant_types_supported"],
        json!(["authorization_code", "refresh_token"])
    );
    assert!(
        meta["scopes_supported"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "read:projects")
    );
    assert!(
        meta["token_endpoint_auth_methods_supported"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "client_secret_post")
    );
    let resource = ok_json(
        anonymous.get("/.well-known/oauth-protected-resource").await,
        200,
    )
    .await;
    assert_eq!(resource["resource"], "https://office.example.test/mcp");
    assert_eq!(
        resource["authorization_servers"],
        json!(["https://office.example.test"])
    );
    assert_eq!(resource["bearer_methods_supported"], json!(["header"]));

    // Public registration (default method "none").
    let created = anonymous
        .post(
            "/oauth/register",
            json!({"client_name": "Cursor", "redirect_uris": ["http://127.0.0.1:9000/cb"]}),
        )
        .await;
    let created = ok_json(created, 201).await;
    assert_eq!(created["token_endpoint_auth_method"], "none");
    assert!(created["client_secret"].is_null());
    assert!(json_str(&created, "client_id").starts_with("tt_app_"));
    assert!(
        created["grant_types"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "refresh_token")
    );
    assert_eq!(created["response_types"], json!(["code"]));
    assert!(
        created["scope"]
            .as_str()
            .unwrap()
            .contains("read:time_entries")
    );

    // Confidential registration gets a secret once, stored only as a hash.
    let created = anonymous
        .post(
            "/oauth/register",
            json!({
                "client_name": "Claude",
                "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"],
                "token_endpoint_auth_method": "client_secret_post"
            }),
        )
        .await;
    let created = ok_json(created, 201).await;
    let secret = json_str(&created, "client_secret");
    assert!(!secret.is_empty());
    assert_eq!(created["client_secret_expires_at"], 0);
    let stored_hash: String = app
        .read({
            let client_id = json_str(&created, "client_id");
            move |r| {
                r.query_row(
                    "SELECT client_secret_hash FROM oauth_applications WHERE client_id = ?1",
                    [client_id],
                    |x| x.get(0),
                )
                .map_err(Into::into)
            }
        })
        .await;
    assert_ne!(stored_hash, secret);

    // Registration never grants admin scopes, even with an admin preset in the request.
    let created = anonymous
        .post(
            "/oauth/register",
            json!({
                "redirect_uris": ["https://www.cursor.com/agents/mcp/oauth/callback"],
                "scope_preset": "admin",
                "scope": "write:invoices read:time_entries"
            }),
        )
        .await;
    let created = ok_json(created, 201).await;
    let scopes: Vec<String> = json_str(&created, "scope")
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    assert!(scopes.iter().any(|s| s == "read:time_entries"));
    assert!(!scopes.iter().any(|s| s == "write:invoices"));

    // Refused registrations.
    let reply = anonymous
        .post("/oauth/register", json!({"client_name": "No URIs"}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "invalid_client_metadata");
    for uri in [
        "https://evil.example/cb",
        "http://localhost.attacker.example/cb",
        "http://evil.example/cb",
        "https://claude.ai/cb#frag",
    ] {
        let reply = anonymous
            .post("/oauth/register", json!({"redirect_uris": [uri]}))
            .await;
        assert_eq!(reply.status, 400, "{uri}");
        assert_eq!(reply.json["error"], "invalid_redirect_uri", "{uri}");
    }
    let reply = anonymous
        .post(
            "/oauth/register",
            json!({
                "redirect_uris": ["http://localhost:3118/cb"],
                "token_endpoint_auth_method": "private_key_jwt"
            }),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "invalid_client_metadata");
    assert!(
        reply.json["error_description"]
            .as_str()
            .unwrap()
            .contains("client_secret_post")
    );

    // Confidential client full flow with the secret in the body.
    let created = anonymous
        .post(
            "/oauth/register",
            json!({
                "client_name": "Claude",
                "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"],
                "token_endpoint_auth_method": "client_secret_post"
            }),
        )
        .await;
    let created = ok_json(created, 201).await;
    let client_id = json_str(&created, "client_id");
    let secret = json_str(&created, "client_secret");
    let member = app.member().await;
    let (_, challenge) = pkce_pair(VERIFIER);
    let reply = post_form(
        &member,
        "/oauth/authorize",
        &[
            ("decision", "approve"),
            ("client_id", &client_id),
            ("redirect_uri", "https://claude.ai/api/mcp/auth_callback"),
            ("scope", "read:time_entries"),
            ("state", "s1"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;
    assert_eq!(reply.status, 302);
    let url = url::Url::parse(&location(&reply)).unwrap();
    let code = url
        .query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned())
        .unwrap();
    let reply = app
        .anonymous()
        .post(
            "/oauth/token",
            json!({
                "grant_type": "authorization_code",
                "code": code,
                "redirect_uri": "https://claude.ai/api/mcp/auth_callback",
                "code_verifier": VERIFIER,
                "client_id": client_id,
                "client_secret": "not-the-secret"
            }),
        )
        .await;
    assert_eq!(reply.status, 401);
    let reply = app
        .anonymous()
        .post(
            "/oauth/token",
            json!({
                "grant_type": "authorization_code",
                "code": code,
                "redirect_uri": "https://claude.ai/api/mcp/auth_callback",
                "code_verifier": VERIFIER,
                "client_id": client_id,
                "client_secret": secret
            }),
        )
        .await;
    let tokens = ok_json(reply, 200).await;
    assert_eq!(tokens["scope"], "read:time_entries");
    let _ = admin;
}
