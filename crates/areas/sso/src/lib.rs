//! Area `sso`: sign-in for large firms — OAuth 2.0 authorization server, OIDC sign-in with PKCE,
//! nonce and key rotation, LDAP with TLS, SAML 2.0 (through `twb-saml`) and SCIM 2.0 users.

pub mod admin;
pub mod auth_method;
pub mod ldap;
pub mod oauth;
pub mod oidc;
pub mod oidc_metadata;
pub mod saml;
pub mod scim;
pub mod settings;
pub mod store;
pub mod types;

use twb_core::{Area, Job, Need, Setting};

/// The public sign-in doors read only a small form or query.
const SIGN_IN_BODY_LIMIT: usize = 2 * 1024 * 1024;

fn all_settings() -> Vec<Setting> {
    let mut list = vec![settings::AUTH_SETTING];
    list.extend_from_slice(settings::OIDC_SETTINGS);
    list.extend_from_slice(settings::LDAP_SETTINGS);
    list.extend_from_slice(settings::SAML_SETTINGS);
    list.extend_from_slice(settings::SCIM_SETTINGS);
    list
}

pub fn area() -> Area {
    Area::new("sso")
        .settings(&all_settings())
        .settings_page("sso", settings::SSO_PAGE)
        .settings_page("sso_oidc", settings::OIDC_PAGE)
        .settings_page("sso_ldap", settings::LDAP_PAGE)
        .settings_page("sso_saml", settings::SAML_KEYS)
        .settings_page("sso_scim", settings::SCIM_KEYS)
        .routes(|r| {
            // OAuth 2.0 authorization server.
            r.get(
                "/oauth/authorize",
                Need::public("OAuth consent screen; checks the sign-in itself"),
                oauth::authorize_get,
            )
            .post(
                "/oauth/authorize",
                Need::public("OAuth consent decision; checks the sign-in itself"),
                oauth::authorize_post,
            )
            .post(
                "/oauth/token",
                Need::public("OAuth client exchanges a code for a token"),
                oauth::token,
            )
            .post(
                "/oauth/revoke",
                Need::public("OAuth client revokes a token"),
                oauth::revoke,
            )
            .post(
                "/oauth/register",
                Need::public("OAuth dynamic client registration"),
                oauth::register,
            )
            .get(
                "/.well-known/oauth-authorization-server",
                Need::public("OAuth server metadata"),
                oauth::well_known,
            )
            .get(
                "/.well-known/oauth-protected-resource",
                Need::public("OAuth protected resource metadata"),
                oauth::well_known_protected_resource,
            )
            .get(
                "/api/v1/oauth/applications",
                Need::signed_in().token("admin:all"),
                oauth::api_list_applications,
            )
            .post(
                "/api/v1/oauth/applications",
                Need::signed_in().token("admin:all"),
                oauth::api_create_application,
            )
            .post(
                "/api/v1/oauth/applications/{id}/rotate",
                Need::admin_or("manage_settings").token("admin:all"),
                oauth::api_rotate_application,
            )
            .delete(
                "/api/v1/oauth/applications/{id}",
                Need::admin_or("manage_settings").token("admin:all"),
                oauth::api_delete_application,
            )
            // OIDC sign-in.
            .get(
                "/login/oidc",
                Need::public("starts OIDC sign-in").body_limit(SIGN_IN_BODY_LIMIT),
                oidc::login,
            )
            .get(
                "/auth/oidc/callback",
                Need::public("OIDC callback with code and state").body_limit(SIGN_IN_BODY_LIMIT),
                oidc::callback,
            )
            // SAML sign-in.
            .get(
                "/auth/saml/login",
                Need::public("starts SAML sign-in").body_limit(SIGN_IN_BODY_LIMIT),
                saml::login,
            )
            .post(
                "/auth/saml/acs",
                Need::public("SAML identity provider posts the response here")
                    .body_limit(SIGN_IN_BODY_LIMIT),
                saml::acs,
            )
            .get(
                "/auth/saml/metadata",
                Need::public("SAML service provider metadata for the IdP")
                    .body_limit(SIGN_IN_BODY_LIMIT),
                saml::metadata,
            )
            // SCIM 2.0 users.
            .get(
                "/scim/v2/ServiceProviderConfig",
                Need::public("SCIM uses its own bearer token"),
                scim::service_provider_config,
            )
            .get(
                "/scim/v2/ResourceTypes",
                Need::public("SCIM uses its own bearer token"),
                scim::resource_types,
            )
            .get(
                "/scim/v2/Schemas",
                Need::public("SCIM uses its own bearer token"),
                scim::schemas,
            )
            .get(
                "/scim/v2/Users",
                Need::public("SCIM uses its own bearer token"),
                scim::list_users,
            )
            .post(
                "/scim/v2/Users",
                Need::public("SCIM uses its own bearer token"),
                scim::create_user,
            )
            .get(
                "/scim/v2/Users/{id}",
                Need::public("SCIM uses its own bearer token"),
                scim::get_user,
            )
            .put(
                "/scim/v2/Users/{id}",
                Need::public("SCIM uses its own bearer token"),
                scim::replace_user,
            )
            .patch(
                "/scim/v2/Users/{id}",
                Need::public("SCIM uses its own bearer token"),
                scim::patch_user,
            )
            .delete(
                "/scim/v2/Users/{id}",
                Need::public("SCIM uses its own bearer token"),
                scim::delete_user,
            )
            // LDAP sign-in fallback door and the sign-in options.
            .post(
                "/api/v1/auth/ldap",
                Need::public("LDAP sign-in").body_limit(SIGN_IN_BODY_LIMIT),
                admin::ldap_login,
            )
            .get(
                "/api/v1/auth/providers",
                Need::public("sign-in options for the sign-in screen"),
                admin::auth_providers,
            )
            // Admin doors for the screens.
            .get(
                "/api/v1/sso/overview",
                Need::admin_or("manage_settings"),
                admin::overview,
            )
            .get(
                "/api/v1/sso/oidc/debug",
                Need::admin_or("manage_settings"),
                oidc::admin_debug,
            )
            .post(
                "/api/v1/sso/oidc/test",
                Need::admin_or("manage_settings"),
                oidc::admin_test,
            )
            .get(
                "/api/v1/sso/oidc/users/{id}",
                Need::admin_or("view_users"),
                oidc::admin_user_detail,
            )
            .get(
                "/api/v1/sso/oidc/wizard",
                Need::admin_or("manage_settings"),
                oidc::admin_wizard_get,
            )
            .post(
                "/api/v1/sso/oidc/wizard/test-connection",
                Need::admin_or("manage_settings"),
                oidc::admin_wizard_test,
            )
            .post(
                "/api/v1/sso/oidc/wizard/validate-config",
                Need::admin_or("manage_settings"),
                oidc::admin_wizard_validate,
            )
            .post(
                "/api/v1/sso/oidc/wizard/generate-config",
                Need::admin_or("manage_settings"),
                oidc::admin_wizard_generate,
            )
            .get(
                "/api/v1/sso/ldap",
                Need::admin_or("manage_settings"),
                admin::ldap_summary,
            )
            .get(
                "/api/v1/sso/ldap/wizard",
                Need::admin_or("manage_settings"),
                admin::ldap_wizard_get,
            )
            .post(
                "/api/v1/sso/ldap/test",
                Need::admin_or("manage_settings"),
                admin::ldap_test,
            )
            .post(
                "/api/v1/sso/ldap/wizard/test-connection",
                Need::admin_or("manage_settings"),
                admin::ldap_wizard_test,
            )
            .post(
                "/api/v1/sso/ldap/wizard/validate-config",
                Need::admin_or("manage_settings"),
                admin::ldap_wizard_validate,
            )
            .post(
                "/api/v1/sso/ldap/wizard/generate-config",
                Need::admin_or("manage_settings"),
                admin::ldap_wizard_generate,
            )
            .get(
                "/api/v1/sso/saml",
                Need::admin_or("manage_settings"),
                saml::summary,
            )
            .get(
                "/api/v1/sso/scim",
                Need::admin_or("manage_settings"),
                scim::summary,
            )
        })
        .login_check(admin::login_check)
        .logout_target(oidc::logout_target)
        .job(Job::every("oidc_metadata_refresh", 60, |app| {
            oidc::refresh_job(app)
        }))
}

twb_core::export_types!(
    "sso",
    types::SsoOverview,
    types::SsoOidcOverview,
    types::SsoLdapOverview,
    types::SsoSamlOverview,
    types::SsoScimOverview,
    types::OidcMetadataView,
    types::OidcDebugConfig,
    types::OidcDebugUser,
    types::OidcDebugView,
    types::OidcTestMessage,
    types::OidcTestResult,
    types::OidcUserProfile,
    types::OidcUserDetail,
    types::OidcWizardConfig,
    types::OidcWizardTestResult,
    types::WizardError,
    types::WizardValidation,
    types::EnvConfigOutput,
    types::LdapDisplay,
    types::LdapSummary,
    types::LdapWizardConfig,
    types::LdapTestResult,
    types::SamlSummary,
    types::ScimSummary,
    types::OAuthApplication,
    types::OAuthApplicationWithSecret,
    types::OAuthApplicationList,
    types::OAuthRotateResult,
    types::OAuthConsentApp,
    types::OAuthConsentInfo,
    types::OAuthConsentDecision,
    types::AuthProviders,
);
