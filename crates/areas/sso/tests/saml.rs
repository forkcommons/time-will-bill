//! SAML 2.0 service provider routes on top of `twb-saml`, with the signed test responses of that
//! crate: metadata, login redirect, ACS sign-in, replay refusal and bad responses.

mod common;

use base64::Engine;
use common::*;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;
use twb_saml::PendingAuthnRequestSnapshot;

const IDP_ENTITY: &str = "https://idp.example.test/metadata";
const SP_ACS: &str = "https://sp.example.test/auth/saml/acs";

fn saml_data(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../saml/tests/data")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

async fn configure_saml(app: &TestApp) {
    set(app, "auth_method", "saml").await;
    set(app, "saml_enabled", "true").await;
    set(app, "app_base_url", "https://sp.example.test").await;
    set(app, "saml_idp_entity_id", IDP_ENTITY).await;
    set(app, "saml_idp_sso_url", "https://idp.example.test/sso").await;
    let cert = saml_data("idp_cert.pem");
    set_secret(app, "saml_idp_x509_cert", &cert).await;
    set(app, "saml_want_assertions_signed", "true").await;
    set(app, "saml_clock_skew_seconds", "120").await;
    set(app, "saml_admin_group", "admins").await;
    set(app, "allow_self_register", "true").await;
}

async fn seed_pending(app: &TestApp, relay: &str, request_id: &str, next: Option<&str>) {
    let mut snapshot = PendingAuthnRequestSnapshot::new(request_id, IDP_ENTITY, "post", SP_ACS);
    snapshot.acs_is_default = true;
    let pending = serde_json::to_string(&snapshot).expect("snapshot json");
    let state = relay.to_owned();
    let next = next.map(str::to_owned);
    app.write(move |tx| {
        twb_sso::store::save_login_state(
            tx,
            "saml",
            &state,
            None,
            None,
            None,
            next.as_deref(),
            Some(&pending),
        )
    })
    .await;
}

fn response_field(xml_name: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(saml_data(xml_name).as_bytes())
}

#[tokio::test]
async fn saml_metadata_and_login_redirect_use_the_configured_settings() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    configure_saml(&app).await;

    let reply = app.anonymous().get("/auth/saml/metadata").await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(header(&reply, "content-type").contains("application/xml"));
    let xml = reply.text();
    assert!(xml.contains("entityID=\"https://sp.example.test/auth/saml/metadata\""));
    assert!(xml.contains("Location=\"https://sp.example.test/auth/saml/acs\""));
    assert!(xml.contains("urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress"));

    // The summary for the admin screen.
    let summary = ok_json(admin.get("/api/v1/sso/saml").await, 200).await;
    assert_eq!(summary["enabled"], true);
    assert_eq!(
        summary["sp_entity_id"],
        "https://sp.example.test/auth/saml/metadata"
    );
    assert_eq!(
        summary["sp_acs_url"],
        "https://sp.example.test/auth/saml/acs"
    );
    assert_eq!(
        summary["metadata_url"],
        "https://sp.example.test/auth/saml/metadata"
    );
    assert_eq!(summary["idp_entity_id"], IDP_ENTITY);
    assert_eq!(summary["idp_cert_set"], true);
    let reply = member.get("/api/v1/sso/saml").await;
    assert_eq!(reply.status, 403);

    // Login redirect carries the request and stores the pending request and next address.
    let reply = app
        .anonymous()
        .get("/auth/saml/login?next=%2Fprojects%2F3")
        .await;
    assert_eq!(reply.status, 302, "{}", reply.text());
    let loc = location(&reply);
    assert!(loc.starts_with("https://idp.example.test/sso?"), "{loc}");
    assert!(loc.contains("SAMLRequest="));
    assert!(loc.contains("RelayState="));
    // Starting SSO signs out an old session cookie first, so the IdP form post is not refused.
    assert!(header(&reply, "set-cookie").contains("Max-Age=0"));
    let (next_url, pending): (Option<String>, Option<String>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT next_url, pending_json FROM sso_login_states WHERE provider = 'saml' ORDER BY id DESC LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(next_url.as_deref(), Some("/projects/3"));
    assert!(pending.as_deref().is_some_and(|text| !text.is_empty()));

    // Disabled: metadata is 404 and login goes back to the sign-in page.
    set(&app, "auth_method", "local").await;
    set(&app, "saml_enabled", "false").await;
    let reply = app.anonymous().get("/auth/saml/metadata").await;
    assert_eq!(reply.status, 404);
    let reply = app.anonymous().get("/auth/saml/login").await;
    assert_eq!(location(&reply), "/sign-in?error=saml_not_enabled");

    // Enabled but the IdP address is missing.
    set(&app, "saml_enabled", "true").await;
    set(&app, "saml_idp_sso_url", "").await;
    let reply = app.anonymous().get("/auth/saml/login").await;
    assert_eq!(location(&reply), "/sign-in?error=saml_not_configured");
    let _ = admin;
}

#[tokio::test]
async fn saml_acs_signs_in_creates_the_user_and_refuses_replays_and_bad_responses() {
    let app = app().await;
    let _admin = app.admin().await;
    configure_saml(&app).await;
    app.set_now("2026-01-15T12:00:00Z");
    let anonymous = app.anonymous();

    // A valid signed assertion for our request: alice is created and made admin by memberOf.
    seed_pending(&app, "relay-1", "_req-valid-1", Some("/projects/2")).await;
    let response = response_field("response_assertion_signed.xml");
    let reply = post_form(
        &anonymous,
        "/auth/saml/acs",
        &[("SAMLResponse", &response), ("RelayState", "relay-1")],
    )
    .await;
    assert_eq!(reply.status, 302, "{}", reply.text());
    assert_eq!(location(&reply), "/projects/2");
    let token = session_token(&reply).expect("session cookie");
    let cookie_client = client_with_session(&app, &token);
    let me = ok_json(cookie_client.get("/api/v1/me").await, 200).await;
    assert_eq!(me["user"]["username"], "alice");
    assert_eq!(me["user"]["auth_provider"], "saml");
    assert_eq!(me["user"]["is_admin"], true);
    assert_eq!(me["user"]["email"], "alice@example.test");
    assert_eq!(me["user"]["full_name"], "Alice Example");
    let (ext_issuer, ext_subject): (String, String) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT external_issuer, external_subject FROM users WHERE email = 'alice@example.test'",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(ext_issuer, IDP_ENTITY);
    assert_eq!(ext_subject, "alice@example.test");

    // The same assertion is refused when it is sent again with a fresh pending request.
    seed_pending(&app, "relay-2", "_req-valid-1", None).await;
    let reply = post_form(
        &anonymous,
        "/auth/saml/acs",
        &[("SAMLResponse", &response), ("RelayState", "relay-2")],
    )
    .await;
    assert_eq!(reply.status, 302);
    assert_eq!(location(&reply), "/sign-in?error=saml_failed");
    assert!(session_token(&reply).is_none());

    // A second, different assertion for the same pending request is refused too.
    seed_pending(&app, "relay-3", "_req-valid-1", None).await;
    let second = response_field("response_assertion_signed_second.xml");
    let reply = post_form(
        &anonymous,
        "/auth/saml/acs",
        &[("SAMLResponse", &second), ("RelayState", "relay-3")],
    )
    .await;
    assert_eq!(reply.status, 302, "{}", reply.text());
    assert_eq!(location(&reply), "/sign-in?error=saml_failed");
    assert!(session_token(&reply).is_none());

    // Unknown RelayState is refused.
    let reply = post_form(
        &anonymous,
        "/auth/saml/acs",
        &[("SAMLResponse", &second), ("RelayState", "no-such-state")],
    )
    .await;
    assert_eq!(location(&reply), "/sign-in?error=saml_failed");

    // Wrong audience, expired and unsigned responses are all refused.
    for (relay, request_id, xml) in [
        ("relay-a", "_req-valid-1", "response_wrong_audience.xml"),
        ("relay-e", "_req-expired-1", "response_expired.xml"),
        ("relay-u", "_req-valid-1", "response_unsigned.xml"),
    ] {
        seed_pending(&app, relay, request_id, None).await;
        let bad = response_field(xml);
        let reply = post_form(
            &anonymous,
            "/auth/saml/acs",
            &[("SAMLResponse", &bad), ("RelayState", relay)],
        )
        .await;
        assert_eq!(location(&reply), "/sign-in?error=saml_failed", "{xml}");
        assert!(session_token(&reply).is_none(), "{xml}");
    }

    // IdP-initiated login (no RelayState) links the existing account by e-mail.
    let unsolicited = response_field("response_unsolicited.xml");
    let reply = post_form(
        &anonymous,
        "/auth/saml/acs",
        &[("SAMLResponse", &unsolicited)],
    )
    .await;
    assert_eq!(reply.status, 302, "{}", reply.text());
    assert_eq!(location(&reply), "/");
    assert!(session_token(&reply).is_some());
    let users: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM users WHERE email = 'alice@example.test'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(users, 1);

    // A missing response field is refused.
    let reply = post_form(&anonymous, "/auth/saml/acs", &[("RelayState", "none")]).await;
    assert_eq!(location(&reply), "/sign-in?error=saml_failed");
}

#[tokio::test]
async fn saml_does_not_create_an_account_when_self_registration_is_off() {
    let app = app().await;
    let _admin = app.admin().await;
    configure_saml(&app).await;
    set(&app, "allow_self_register", "false").await;
    app.set_now("2026-01-15T12:00:00Z");
    seed_pending(&app, "relay-off", "_req-valid-1", None).await;
    let response = response_field("response_assertion_signed.xml");
    let reply = post_form(
        &app.anonymous(),
        "/auth/saml/acs",
        &[("SAMLResponse", &response), ("RelayState", "relay-off")],
    )
    .await;
    assert_eq!(reply.status, 302);
    assert_eq!(
        location(&reply),
        "/sign-in?error=self_registration_disabled"
    );
    assert!(session_token(&reply).is_none());
    let users: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM users WHERE email = 'alice@example.test'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(users, 0);
    let _ = json!({});
}
