//! Shapes of the JSON replies, written to `web/src/areas/sso/types/` by `export_types`.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
pub struct SsoOverview {
    pub app_base_url_set: bool,
    pub auth_method: String,
    pub includes_local: bool,
    pub includes_oidc: bool,
    pub includes_ldap: bool,
    pub includes_saml: bool,
    pub oidc: SsoOidcOverview,
    pub ldap: SsoLdapOverview,
    pub saml: SsoSamlOverview,
    pub scim: SsoScimOverview,
    pub oauth_application_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SsoOidcOverview {
    pub configured: bool,
    pub issuer: String,
    pub client_secret_set: bool,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SsoLdapOverview {
    pub configured: bool,
    pub host: String,
    pub port: i64,
    pub bind_password_set: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SsoSamlOverview {
    pub enabled: bool,
    pub idp_configured: bool,
    pub metadata_url: String,
    pub acs_url: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SsoScimOverview {
    pub enabled: bool,
    pub token_set: bool,
    pub users_url: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcMetadataView {
    pub issuer: Option<String>,
    pub authorization_endpoint: Option<String>,
    pub token_endpoint: Option<String>,
    pub userinfo_endpoint: Option<String>,
    pub end_session_endpoint: Option<String>,
    pub jwks_uri: Option<String>,
    pub scopes_supported: Vec<String>,
    pub response_types_supported: Vec<String>,
    pub grant_types_supported: Vec<String>,
    pub token_endpoint_auth_methods_supported: Vec<String>,
    pub claims_supported: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcDebugConfig {
    pub enabled: bool,
    pub auth_method: String,
    pub issuer: String,
    pub client_id: String,
    pub client_secret_set: bool,
    pub redirect_uri: String,
    pub scopes: String,
    pub username_claim: String,
    pub email_claim: String,
    pub full_name_claim: String,
    pub groups_claim: String,
    pub admin_group: String,
    pub admin_emails: Vec<String>,
    pub post_logout_redirect: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcDebugUser {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub role: String,
    pub is_admin: bool,
    pub is_active: bool,
    pub last_login: Option<String>,
    pub oidc_sub: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcDebugView {
    pub app_base_url_set: bool,
    pub oidc_config: OidcDebugConfig,
    pub metadata: Option<OidcMetadataView>,
    pub metadata_error: Option<String>,
    pub well_known_url: Option<String>,
    pub oidc_users: Vec<OidcDebugUser>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcTestMessage {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcTestResult {
    pub success: bool,
    pub messages: Vec<OidcTestMessage>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcUserProfile {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub role: String,
    pub is_admin: bool,
    pub is_active: bool,
    pub preferred_language: Option<String>,
    pub theme_preference: Option<String>,
    pub created_at: String,
    pub last_login: Option<String>,
    pub oidc_issuer: Option<String>,
    pub oidc_sub: Option<String>,
    pub auth_provider: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcUserDetail {
    pub user: OidcUserProfile,
    pub project_count: i64,
    pub time_entry_count: i64,
    pub task_count: i64,
    pub has_active_timer: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcWizardConfig {
    pub auth_method: String,
    pub issuer: String,
    pub client_id: String,
    pub client_secret_set: bool,
    pub redirect_uri: String,
    pub scopes: String,
    pub username_claim: String,
    pub email_claim: String,
    pub full_name_claim: String,
    pub groups_claim: String,
    pub admin_group: String,
    pub admin_emails: String,
    pub post_logout_redirect: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OidcWizardTestResult {
    pub success: bool,
    pub dns_resolved: bool,
    pub dns_strategy: Option<String>,
    pub dns_ip: Option<String>,
    pub metadata: Option<OidcMetadataView>,
    pub error: Option<String>,
    pub hostname: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WizardError {
    pub field: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WizardValidation {
    pub valid: bool,
    pub errors: Vec<WizardError>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EnvConfigOutput {
    pub success: bool,
    pub env_content: String,
    pub docker_compose_content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub redirect_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LdapDisplay {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub use_ssl: bool,
    pub use_tls: bool,
    pub base_dn: String,
    pub user_dn: String,
    pub login_attr: String,
    pub admin_group: String,
    pub required_group: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LdapSummary {
    pub ldap_settings: LdapDisplay,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LdapWizardConfig {
    pub auth_method: String,
    pub ldap_host: String,
    pub ldap_port: i64,
    pub ldap_use_ssl: bool,
    pub ldap_use_tls: bool,
    pub ldap_bind_dn: String,
    pub bind_password_set: bool,
    pub ldap_base_dn: String,
    pub ldap_user_dn: String,
    pub ldap_user_object_class: String,
    pub ldap_user_login_attr: String,
    pub ldap_user_email_attr: String,
    pub ldap_user_fname_attr: String,
    pub ldap_user_lname_attr: String,
    pub ldap_group_dn: String,
    pub ldap_group_object_class: String,
    pub ldap_admin_group: String,
    pub ldap_required_group: String,
    pub ldap_tls_ca_cert_file: String,
    pub ldap_timeout: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LdapTestResult {
    pub success: bool,
    pub message: String,
    pub user_count: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SamlSummary {
    pub app_base_url_set: bool,
    pub enabled: bool,
    pub sp_entity_id: String,
    pub sp_acs_url: String,
    pub metadata_url: String,
    pub idp_entity_id: String,
    pub idp_sso_url: String,
    pub idp_metadata_url: String,
    pub idp_cert_set: bool,
    pub sp_cert_set: bool,
    pub sp_key_set: bool,
    pub want_assertions_signed: bool,
    pub clock_skew_seconds: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ScimSummary {
    pub enabled: bool,
    pub token_set: bool,
    pub base_url: String,
    pub users_url: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OAuthApplication {
    pub id: i64,
    pub client_id: String,
    pub name: String,
    pub description: Option<String>,
    pub redirect_uris: Vec<String>,
    pub allowed_scopes: Vec<String>,
    pub grant_types: Vec<String>,
    pub is_confidential: bool,
    pub is_active: bool,
    pub owner_user_id: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OAuthApplicationWithSecret {
    pub id: i64,
    pub client_id: String,
    pub name: String,
    pub description: Option<String>,
    pub redirect_uris: Vec<String>,
    pub allowed_scopes: Vec<String>,
    pub grant_types: Vec<String>,
    pub is_confidential: bool,
    pub is_active: bool,
    pub owner_user_id: i64,
    pub created_at: String,
    pub updated_at: String,
    pub client_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OAuthApplicationList {
    pub applications: Vec<OAuthApplication>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OAuthRotateResult {
    pub application: OAuthApplication,
    pub client_secret: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OAuthConsentApp {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub client_id: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OAuthConsentInfo {
    pub application: OAuthConsentApp,
    pub client_id: String,
    pub redirect_uri: String,
    pub scope: String,
    pub scope_list: Vec<String>,
    pub state: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OAuthConsentDecision {
    pub redirect_to: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AuthProviders {
    pub auth_method: String,
    pub includes_local: bool,
    pub includes_ldap: bool,
    pub includes_oidc: bool,
    pub includes_saml: bool,
    pub requires_password_form: bool,
    pub allows_passwordless_login: bool,
    pub forgot_password_available: bool,
    pub oidc_configured: bool,
    pub ldap_enabled: bool,
    pub saml_enabled: bool,
}
