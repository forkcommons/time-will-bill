//! F5: with no office address (app_base_url empty), SAML and OIDC sign-in must
//! not take the receiver address from the request Host header, the admin page
//! says the office address must be set, and sign-in is refused until then.

mod common;

use base64::Engine;
use common::*;
use twb_core::testing::{Client, TestApp};
use twb_saml::PendingAuthnRequestSnapshot;

const IDP_ENTITY: &str = "https://idp.example.test/metadata";
const OTHER_ACS: &str = "http://other.example.test/auth/saml/acs";

fn saml_data(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../saml/tests/data")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

async fn configure_saml_without_base(app: &TestApp) {
    set(app, "auth_method", "saml").await;
    set(app, "saml_enabled", "true").await;
    set(app, "app_base_url", "").await;
    set(app, "saml_sp_entity_id", "").await;
    set(app, "saml_sp_acs_url", "").await;
    set(app, "saml_idp_entity_id", IDP_ENTITY).await;
    set(app, "saml_idp_sso_url", "https://idp.example.test/sso").await;
    let cert = saml_data("idp_cert.pem");
    set_secret(app, "saml_idp_x509_cert", &cert).await;
    set(app, "saml_want_assertions_signed", "true").await;
    set(app, "saml_clock_skew_seconds", "120").await;
    set(app, "saml_admin_group", "admins").await;
    set(app, "allow_self_register", "true").await;
}

async fn seed_pending(app: &TestApp, relay: &str, request_id: &str) {
    let mut snapshot = PendingAuthnRequestSnapshot::new(request_id, IDP_ENTITY, "post", OTHER_ACS);
    snapshot.acs_is_default = true;
    let pending = serde_json::to_string(&snapshot).expect("snapshot json");
    let state = relay.to_owned();
    app.write(move |tx| {
        twb_sso::store::save_login_state(tx, "saml", &state, None, None, None, None, Some(&pending))
    })
    .await;
}

async fn post_saml_response(
    client: &Client,
    xml_name: &str,
    relay: &str,
) -> twb_core::testing::Reply {
    let response = base64::engine::general_purpose::STANDARD.encode(saml_data(xml_name).as_bytes());
    post_form(
        client,
        "/auth/saml/acs",
        &[("SAMLResponse", &response), ("RelayState", relay)],
    )
    .await
}

#[tokio::test]
async fn saml_without_office_address_refuses_sign_in_and_never_uses_host() {
    let app = app().await;
    let _admin = app.admin().await;
    configure_saml_without_base(&app).await;
    app.set_now("2026-01-15T12:00:00Z");

    // Login through a forged Host header: no redirect to the IdP with a Host receiver.
    let forged = app.anonymous().with_header("host", "other.example.test");
    let reply = forged.get("/auth/saml/login").await;
    println!(
        "F5 saml login empty base Host other: status={} location={}",
        reply.status,
        location(&reply)
    );
    assert_eq!(reply.status, 302);
    assert!(
        location(&reply).starts_with("/sign-in?error="),
        "login must be refused, got {}",
        location(&reply)
    );
    assert!(!location(&reply).contains("other.example.test"));

    // Metadata through a forged Host header does not name the other receiver.
    let reply = forged.get("/auth/saml/metadata").await;
    let text = reply.text();
    println!(
        "F5 saml metadata empty base Host other: status={} body={text}",
        reply.status
    );
    assert!(!text.contains("other.example.test"));
    assert_ne!(reply.status, 200, "metadata must not be built from Host");

    // An answer addressed to the Host receiver must not sign anyone in.
    seed_pending(&app, "relay-other", "_req-other-1").await;
    let reply = post_saml_response(&forged, "response_other_receiver.xml", "relay-other").await;
    println!(
        "F5 saml acs empty base Host other: status={} location={} cookie={}",
        reply.status,
        location(&reply),
        session_token(&reply).is_some()
    );
    assert_eq!(reply.status, 302);
    assert!(location(&reply).starts_with("/sign-in?error="));
    assert!(session_token(&reply).is_none());

    // The admin settings reply says the office web address must be set.
    let admin = app.admin().await;
    let summary = ok_json(admin.get("/api/v1/sso/saml").await, 200).await;
    assert_eq!(summary["app_base_url_set"], false, "{summary}");
    let overview = ok_json(admin.get("/api/v1/sso/overview").await, 200).await;
    assert_eq!(overview["app_base_url_set"], false, "{overview}");
}

#[tokio::test]
async fn saml_with_office_address_refuses_an_answer_for_another_receiver() {
    let app = app().await;
    let _admin = app.admin().await;
    configure_saml_without_base(&app).await;
    set(&app, "app_base_url", "https://sp.example.test").await;
    app.set_now("2026-01-15T12:00:00Z");
    seed_pending(&app, "relay-other", "_req-other-1").await;
    let forged = app.anonymous().with_header("host", "other.example.test");
    let reply = post_saml_response(&forged, "response_other_receiver.xml", "relay-other").await;
    println!(
        "F5 saml base set, Host other: status={} location={} cookie={}",
        reply.status,
        location(&reply),
        session_token(&reply).is_some()
    );
    assert!(location(&reply).starts_with("/sign-in?error="));
    assert!(session_token(&reply).is_none());
}

#[tokio::test]
async fn oidc_without_office_address_refuses_sign_in_and_never_uses_host() {
    let app = app().await;
    let admin = app.admin().await;
    set(&app, "auth_method", "oidc").await;
    set(&app, "app_base_url", "").await;
    set(&app, "oidc_issuer", "https://idp.example.test").await;
    set(&app, "oidc_client_id", "client-1").await;
    set_secret(&app, "oidc_client_secret", "secret-1").await;
    set(&app, "oidc_redirect_uri", "").await;

    let forged = app.anonymous().with_header("host", "other.example.test");
    let reply = forged.get("/login/oidc").await;
    println!(
        "F5 oidc login empty base Host other: status={} location={}",
        reply.status,
        location(&reply)
    );
    assert_eq!(reply.status, 302);
    assert!(
        location(&reply).starts_with("/sign-in?error="),
        "OIDC login must be refused without an office address, got {}",
        location(&reply)
    );
    assert!(!location(&reply).contains("other.example.test"));

    let debug = ok_json(admin.get("/api/v1/sso/oidc/debug").await, 200).await;
    assert_eq!(debug["app_base_url_set"], false, "{debug}");
    assert!(
        !debug["oidc_config"]["redirect_uri"]
            .as_str()
            .unwrap_or("")
            .contains("other.example.test")
    );
}

#[tokio::test]
async fn public_saml_acs_takes_only_a_small_body() {
    let app = app().await;
    let _admin = app.admin().await;
    configure_saml_without_base(&app).await;
    set(&app, "app_base_url", "https://sp.example.test").await;

    // 3 MiB of form data is much larger than any valid 1 MiB XML SAML answer.
    let body = vec![b'A'; 3 * 1024 * 1024];
    let started = std::time::Instant::now();
    let reply = app
        .anonymous()
        .send(
            twb_core::axum::http::Method::POST,
            "/auth/saml/acs",
            "application/x-www-form-urlencoded",
            body,
        )
        .await;
    let elapsed = started.elapsed();
    println!(
        "F5 saml acs 3 MiB body: status={} elapsed={elapsed:?}",
        reply.status
    );
    assert_eq!(reply.status, 413, "{}", reply.text());
    assert!(
        elapsed < std::time::Duration::from_millis(500),
        "large public body took {elapsed:?}"
    );
}
