//! The sign-in method, the settings pages of the sso area, the providers door and the overview.

mod common;

use common::*;
use twb_core::serde_json::json;

#[tokio::test]
async fn auth_method_choices_and_the_sign_in_providers_door() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let anonymous = app.anonymous();

    let providers = ok_json(anonymous.get("/api/v1/auth/providers").await, 200).await;
    assert_eq!(providers["auth_method"], "local");
    assert_eq!(providers["includes_local"], true);
    assert_eq!(providers["includes_ldap"], false);
    assert_eq!(providers["includes_oidc"], false);
    assert_eq!(providers["includes_saml"], false);
    assert_eq!(providers["requires_password_form"], true);
    assert_eq!(providers["allows_passwordless_login"], false);
    assert_eq!(providers["forgot_password_available"], true);
    assert_eq!(providers["oidc_configured"], false);

    // Change the method through the settings page.
    let saved = save_settings(&app, &admin, "sso", json!({"auth_method": "oidc"})).await;
    assert_eq!(saved["auth_method"], "oidc");
    let providers = ok_json(anonymous.get("/api/v1/auth/providers").await, 200).await;
    assert_eq!(providers["includes_oidc"], true);
    assert_eq!(providers["includes_local"], false);
    assert_eq!(providers["includes_ldap"], false);
    assert_eq!(providers["includes_saml"], false);
    assert_eq!(providers["requires_password_form"], false);
    assert_eq!(providers["forgot_password_available"], false);
    assert_eq!(providers["oidc_configured"], false);

    let reply = member
        .put("/api/v1/settings/sso", json!({"auth_method": "all"}))
        .await;
    assert_eq!(reply.status, 403);

    let reply = admin
        .put("/api/v1/settings/sso", json!({"auth_method": "nonsense"}))
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        !reply.json["fields"]["auth_method"]
            .as_str()
            .unwrap_or("")
            .is_empty()
    );

    save_settings(&app, &admin, "sso", json!({"auth_method": "none"})).await;
    let providers = ok_json(anonymous.get("/api/v1/auth/providers").await, 200).await;
    assert_eq!(providers["allows_passwordless_login"], true);
    assert_eq!(providers["requires_password_form"], false);

    save_settings(&app, &admin, "sso", json!({"auth_method": "all"})).await;
    let providers = ok_json(anonymous.get("/api/v1/auth/providers").await, 200).await;
    assert_eq!(providers["includes_local"], true);
    assert_eq!(providers["includes_ldap"], true);
    assert_eq!(providers["includes_oidc"], true);
    assert_eq!(providers["includes_saml"], true);
    assert_eq!(providers["ldap_enabled"], true);
    assert_eq!(providers["requires_password_form"], true);
}

#[tokio::test]
async fn sso_settings_pages_save_values_keep_secrets_and_show_the_overview() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    set(&app, "app_base_url", "https://office.example.test").await;

    // OIDC page: a secret is never sent back and empty values keep the stored secret.
    let saved = save_settings(
        &app,
        &admin,
        "sso_oidc",
        json!({
            "auth_method": "oidc",
            "oidc_issuer": "https://idp.example.test",
            "oidc_client_id": "client-1",
            "oidc_client_secret": "top-secret-value",
            "oidc_scopes": "openid profile email groups",
            "oidc_admin_emails": "boss@example.test, admin@example.test",
            "oidc_role_sync_mode": "sync"
        }),
    )
    .await;
    assert_eq!(saved["oidc_client_secret"], "");
    assert_eq!(saved["oidc_issuer"], "https://idp.example.test");
    assert_eq!(saved["oidc_role_sync_mode"], "sync");
    let got = settings_page_get(&app, &admin, "sso_oidc").await;
    assert_eq!(got["oidc_client_secret"], "");
    assert_eq!(got["auth_method"], "oidc");
    let stored: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT value FROM core_settings WHERE key = 'oidc_client_secret'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_ne!(stored, "top-secret-value");
    assert!(stored.len() > "top-secret-value".len());

    // Saving without the secret keeps it.
    save_settings(
        &app,
        &admin,
        "sso_oidc",
        json!({"oidc_client_id": "client-2"}),
    )
    .await;
    let overview = ok_json(admin.get("/api/v1/sso/overview").await, 200).await;
    assert_eq!(overview["auth_method"], "oidc");
    assert_eq!(overview["includes_oidc"], true);
    assert_eq!(overview["oidc"]["configured"], true);
    assert_eq!(overview["oidc"]["issuer"], "https://idp.example.test");
    assert_eq!(overview["oidc"]["client_secret_set"], true);
    assert_eq!(
        overview["oidc"]["redirect_uri"],
        "https://office.example.test/auth/oidc/callback"
    );
    assert_eq!(overview["ldap"]["configured"], false);
    assert_eq!(overview["saml"]["enabled"], false);
    assert_eq!(overview["scim"]["enabled"], false);
    assert_eq!(overview["oauth_application_count"], 0);

    // LDAP page: partial save and the kept bind password.
    save_settings(
        &app,
        &admin,
        "sso_ldap",
        json!({
            "ldap_host": "ldap.example.test",
            "ldap_port": 636,
            "ldap_use_ssl": true,
            "ldap_bind_dn": "cn=reader,dc=example,dc=test",
            "ldap_bind_password": "bind-secret"
        }),
    )
    .await;
    let saved = save_settings(&app, &admin, "sso_ldap", json!({"ldap_use_tls": false})).await;
    assert_eq!(saved["ldap_bind_password"], "");
    assert_eq!(saved["ldap_host"], "ldap.example.test");
    let wizard = ok_json(admin.get("/api/v1/sso/ldap/wizard").await, 200).await;
    assert_eq!(wizard["bind_password_set"], true);
    assert_eq!(wizard["ldap_host"], "ldap.example.test");
    assert_eq!(wizard["ldap_port"], 636);
    assert_eq!(wizard["ldap_use_ssl"], true);

    // SAML and SCIM pages.
    let saml = save_settings(
        &app,
        &admin,
        "sso_saml",
        json!({
            "saml_enabled": true,
            "saml_idp_entity_id": "https://idp.example.test/metadata",
            "saml_idp_sso_url": "https://idp.example.test/sso",
            "saml_sp_private_key": "private-key-value"
        }),
    )
    .await;
    assert_eq!(saml["saml_sp_private_key"], "");
    assert_eq!(saml["saml_enabled"], true);
    let summary = ok_json(admin.get("/api/v1/sso/saml").await, 200).await;
    assert_eq!(summary["enabled"], true);
    assert_eq!(summary["sp_key_set"], true);
    assert_eq!(
        summary["sp_entity_id"],
        "https://office.example.test/auth/saml/metadata"
    );

    let scim = save_settings(
        &app,
        &admin,
        "sso_scim",
        json!({"scim_enabled": true, "scim_bearer_token": "scim-token"}),
    )
    .await;
    assert_eq!(scim["scim_bearer_token"], "");
    let summary = ok_json(admin.get("/api/v1/sso/scim").await, 200).await;
    assert_eq!(summary["enabled"], true);
    assert_eq!(summary["token_set"], true);
    assert_eq!(
        summary["users_url"],
        "https://office.example.test/scim/v2/Users"
    );

    // Another person may not read the admin doors.
    for path in [
        "/api/v1/sso/overview",
        "/api/v1/sso/oidc/debug",
        "/api/v1/sso/ldap/wizard",
        "/api/v1/sso/saml",
        "/api/v1/sso/scim",
        "/api/v1/oauth/applications",
    ] {
        let reply = member.get(path).await;
        assert_eq!(reply.status, 403, "{path}");
    }
    let reply = member
        .put("/api/v1/settings/sso_oidc", json!({"oidc_issuer": "x"}))
        .await;
    assert_eq!(reply.status, 403);

    // Without app_base_url the metadata uses the request host.
    set(&app, "app_base_url", "").await;
    let meta = ok_json(
        app.anonymous()
            .get("/.well-known/oauth-authorization-server")
            .await,
        200,
    )
    .await;
    assert!(
        meta["issuer"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost")
    );
}
