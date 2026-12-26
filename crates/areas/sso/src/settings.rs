//! Settings of the sso area and the old `Config` values they replace.

use twb_core::{Reader, Result, Setting};

pub const AUTH_METHOD: &str = "auth_method";

pub const OIDC_ISSUER: &str = "oidc_issuer";
pub const OIDC_CLIENT_ID: &str = "oidc_client_id";
pub const OIDC_CLIENT_SECRET: &str = "oidc_client_secret";
pub const OIDC_REDIRECT_URI: &str = "oidc_redirect_uri";
pub const OIDC_SCOPES: &str = "oidc_scopes";
pub const OIDC_USERNAME_CLAIM: &str = "oidc_username_claim";
pub const OIDC_FULL_NAME_CLAIM: &str = "oidc_full_name_claim";
pub const OIDC_EMAIL_CLAIM: &str = "oidc_email_claim";
pub const OIDC_GROUPS_CLAIM: &str = "oidc_groups_claim";
pub const OIDC_ADMIN_GROUP: &str = "oidc_admin_group";
pub const OIDC_ADMIN_EMAILS: &str = "oidc_admin_emails";
pub const OIDC_POST_LOGOUT_REDIRECT_URI: &str = "oidc_post_logout_redirect_uri";
pub const OIDC_ROLE_GROUP_MAP: &str = "oidc_role_group_map";
pub const OIDC_ROLE_SYNC_MODE: &str = "oidc_role_sync_mode";
pub const OIDC_NEVER_REVOKE_USER_IDS: &str = "oidc_never_revoke_user_ids";
pub const OIDC_METADATA_FETCH_TIMEOUT: &str = "oidc_metadata_fetch_timeout";
pub const OIDC_METADATA_RETRY_ATTEMPTS: &str = "oidc_metadata_retry_attempts";
pub const OIDC_METADATA_RETRY_DELAY: &str = "oidc_metadata_retry_delay";
pub const OIDC_DNS_RESOLUTION_STRATEGY: &str = "oidc_dns_resolution_strategy";
pub const OIDC_IP_CACHE_TTL: &str = "oidc_ip_cache_ttl";
pub const OIDC_METADATA_REFRESH_INTERVAL: &str = "oidc_metadata_refresh_interval";
pub const OIDC_USE_IP_DIRECTLY: &str = "oidc_use_ip_directly";
pub const OIDC_USE_DOCKER_INTERNAL: &str = "oidc_use_docker_internal";

pub const LDAP_HOST: &str = "ldap_host";
pub const LDAP_PORT: &str = "ldap_port";
pub const LDAP_USE_SSL: &str = "ldap_use_ssl";
pub const LDAP_USE_TLS: &str = "ldap_use_tls";
pub const LDAP_BIND_DN: &str = "ldap_bind_dn";
pub const LDAP_BIND_PASSWORD: &str = "ldap_bind_password";
pub const LDAP_BASE_DN: &str = "ldap_base_dn";
pub const LDAP_USER_DN: &str = "ldap_user_dn";
pub const LDAP_USER_OBJECT_CLASS: &str = "ldap_user_object_class";
pub const LDAP_USER_LOGIN_ATTR: &str = "ldap_user_login_attr";
pub const LDAP_USER_EMAIL_ATTR: &str = "ldap_user_email_attr";
pub const LDAP_USER_FNAME_ATTR: &str = "ldap_user_fname_attr";
pub const LDAP_USER_LNAME_ATTR: &str = "ldap_user_lname_attr";
pub const LDAP_GROUP_DN: &str = "ldap_group_dn";
pub const LDAP_GROUP_OBJECT_CLASS: &str = "ldap_group_object_class";
pub const LDAP_ADMIN_GROUP: &str = "ldap_admin_group";
pub const LDAP_REQUIRED_GROUP: &str = "ldap_required_group";
pub const LDAP_TLS_CA_CERT_FILE: &str = "ldap_tls_ca_cert_file";
pub const LDAP_TIMEOUT: &str = "ldap_timeout";

pub const SAML_ENABLED: &str = "saml_enabled";
pub const SAML_SP_ENTITY_ID: &str = "saml_sp_entity_id";
pub const SAML_SP_ACS_URL: &str = "saml_sp_acs_url";
pub const SAML_SP_X509_CERT: &str = "saml_sp_x509_cert";
pub const SAML_SP_PRIVATE_KEY: &str = "saml_sp_private_key";
pub const SAML_IDP_ENTITY_ID: &str = "saml_idp_entity_id";
pub const SAML_IDP_SSO_URL: &str = "saml_idp_sso_url";
pub const SAML_IDP_X509_CERT: &str = "saml_idp_x509_cert";
pub const SAML_IDP_METADATA_URL: &str = "saml_idp_metadata_url";
pub const SAML_WANT_ASSERTIONS_SIGNED: &str = "saml_want_assertions_signed";
pub const SAML_CLOCK_SKEW_SECONDS: &str = "saml_clock_skew_seconds";
pub const SAML_ADMIN_GROUP: &str = "saml_admin_group";
pub const SAML_ADMIN_EMAILS: &str = "saml_admin_emails";

pub const SCIM_ENABLED: &str = "scim_enabled";
pub const SCIM_BEARER_TOKEN: &str = "scim_bearer_token";

pub const OIDC_KEYS: &[&str] = &[
    OIDC_ISSUER,
    OIDC_CLIENT_ID,
    OIDC_CLIENT_SECRET,
    OIDC_REDIRECT_URI,
    OIDC_SCOPES,
    OIDC_USERNAME_CLAIM,
    OIDC_FULL_NAME_CLAIM,
    OIDC_EMAIL_CLAIM,
    OIDC_GROUPS_CLAIM,
    OIDC_ADMIN_GROUP,
    OIDC_ADMIN_EMAILS,
    OIDC_POST_LOGOUT_REDIRECT_URI,
    OIDC_ROLE_GROUP_MAP,
    OIDC_ROLE_SYNC_MODE,
    OIDC_NEVER_REVOKE_USER_IDS,
    OIDC_METADATA_FETCH_TIMEOUT,
    OIDC_METADATA_RETRY_ATTEMPTS,
    OIDC_METADATA_RETRY_DELAY,
    OIDC_DNS_RESOLUTION_STRATEGY,
    OIDC_IP_CACHE_TTL,
    OIDC_METADATA_REFRESH_INTERVAL,
    OIDC_USE_IP_DIRECTLY,
    OIDC_USE_DOCKER_INTERNAL,
];

pub const LDAP_KEYS: &[&str] = &[
    LDAP_HOST,
    LDAP_PORT,
    LDAP_USE_SSL,
    LDAP_USE_TLS,
    LDAP_BIND_DN,
    LDAP_BIND_PASSWORD,
    LDAP_BASE_DN,
    LDAP_USER_DN,
    LDAP_USER_OBJECT_CLASS,
    LDAP_USER_LOGIN_ATTR,
    LDAP_USER_EMAIL_ATTR,
    LDAP_USER_FNAME_ATTR,
    LDAP_USER_LNAME_ATTR,
    LDAP_GROUP_DN,
    LDAP_GROUP_OBJECT_CLASS,
    LDAP_ADMIN_GROUP,
    LDAP_REQUIRED_GROUP,
    LDAP_TLS_CA_CERT_FILE,
    LDAP_TIMEOUT,
];

pub const SAML_KEYS: &[&str] = &[
    SAML_ENABLED,
    SAML_SP_ENTITY_ID,
    SAML_SP_ACS_URL,
    SAML_SP_X509_CERT,
    SAML_SP_PRIVATE_KEY,
    SAML_IDP_ENTITY_ID,
    SAML_IDP_SSO_URL,
    SAML_IDP_X509_CERT,
    SAML_IDP_METADATA_URL,
    SAML_WANT_ASSERTIONS_SIGNED,
    SAML_CLOCK_SKEW_SECONDS,
    SAML_ADMIN_GROUP,
    SAML_ADMIN_EMAILS,
];

pub const SCIM_KEYS: &[&str] = &[SCIM_ENABLED, SCIM_BEARER_TOKEN];

pub const OIDC_SETTINGS: &[Setting] = &[
    Setting::text(OIDC_ISSUER, "", "OIDC issuer URL"),
    Setting::text(OIDC_CLIENT_ID, "", "OIDC client ID"),
    Setting::secret(OIDC_CLIENT_SECRET, "OIDC client secret"),
    Setting::text(OIDC_REDIRECT_URI, "", "OIDC redirect URI"),
    Setting::text(OIDC_SCOPES, "openid profile email", "OIDC scopes"),
    Setting::text(
        OIDC_USERNAME_CLAIM,
        "preferred_username",
        "Claim with the user name",
    ),
    Setting::text(OIDC_FULL_NAME_CLAIM, "name", "Claim with the full name"),
    Setting::text(OIDC_EMAIL_CLAIM, "email", "Claim with the e-mail address"),
    Setting::text(OIDC_GROUPS_CLAIM, "groups", "Claim with the groups"),
    Setting::text(OIDC_ADMIN_GROUP, "", "Group that grants administrator"),
    Setting::text(
        OIDC_ADMIN_EMAILS,
        "",
        "E-mail addresses that grant administrator",
    ),
    Setting::text(
        OIDC_POST_LOGOUT_REDIRECT_URI,
        "",
        "Address after sign-out at the provider",
    ),
    Setting::text(OIDC_ROLE_GROUP_MAP, "", "Group to role map (JSON)"),
    Setting::choice(
        OIDC_ROLE_SYNC_MODE,
        &["additive", "sync"],
        "additive",
        "How group roles are synced",
    ),
    Setting::text(
        OIDC_NEVER_REVOKE_USER_IDS,
        "",
        "User IDs whose roles are never removed",
    ),
    Setting::int(
        OIDC_METADATA_FETCH_TIMEOUT,
        "10",
        "Seconds to wait for provider metadata",
    )
    .range(1, 300),
    Setting::int(
        OIDC_METADATA_RETRY_ATTEMPTS,
        "3",
        "Tries to fetch provider metadata",
    )
    .range(0, 20),
    Setting::int(
        OIDC_METADATA_RETRY_DELAY,
        "2",
        "Seconds between provider metadata tries",
    )
    .range(0, 60),
    Setting::choice(
        OIDC_DNS_RESOLUTION_STRATEGY,
        &["auto", "socket", "getaddrinfo", "both"],
        "auto",
        "Name resolution strategy",
    ),
    Setting::int(
        OIDC_IP_CACHE_TTL,
        "300",
        "Seconds to keep resolved addresses",
    )
    .range(0, 86_400),
    Setting::int(
        OIDC_METADATA_REFRESH_INTERVAL,
        "3600",
        "Seconds between metadata refreshes (0 off)",
    )
    .range(0, 86_400),
    Setting::bool(
        OIDC_USE_IP_DIRECTLY,
        true,
        "Use a resolved address for http issuers",
    ),
    Setting::bool(
        OIDC_USE_DOCKER_INTERNAL,
        true,
        "Try Docker service names when the issuer cannot be resolved",
    ),
];

pub const LDAP_SETTINGS: &[Setting] = &[
    Setting::text(LDAP_HOST, "localhost", "LDAP host"),
    Setting::int(LDAP_PORT, "389", "LDAP port").range(1, 65_535),
    Setting::bool(LDAP_USE_SSL, false, "Use LDAPS"),
    Setting::bool(LDAP_USE_TLS, false, "Use StartTLS"),
    Setting::text(LDAP_BIND_DN, "", "Bind DN"),
    Setting::secret(LDAP_BIND_PASSWORD, "Bind password"),
    Setting::text(LDAP_BASE_DN, "dc=example,dc=com", "Base DN"),
    Setting::text(LDAP_USER_DN, "ou=users", "User subtree"),
    Setting::text(LDAP_USER_OBJECT_CLASS, "inetOrgPerson", "User object class"),
    Setting::text(LDAP_USER_LOGIN_ATTR, "uid", "Login attribute"),
    Setting::text(LDAP_USER_EMAIL_ATTR, "mail", "E-mail attribute"),
    Setting::text(LDAP_USER_FNAME_ATTR, "givenName", "First name attribute"),
    Setting::text(LDAP_USER_LNAME_ATTR, "sn", "Last name attribute"),
    Setting::text(LDAP_GROUP_DN, "ou=groups", "Group subtree"),
    Setting::text(
        LDAP_GROUP_OBJECT_CLASS,
        "groupOfNames",
        "Group object class",
    ),
    Setting::text(LDAP_ADMIN_GROUP, "", "Admin group (CN)"),
    Setting::text(LDAP_REQUIRED_GROUP, "", "Required group (CN)"),
    Setting::text(LDAP_TLS_CA_CERT_FILE, "", "TLS CA certificate file"),
    Setting::int(LDAP_TIMEOUT, "10", "LDAP timeout in seconds").range(1, 120),
];

pub const SAML_SETTINGS: &[Setting] = &[
    Setting::bool(SAML_ENABLED, false, "SAML sign-in is on"),
    Setting::text(SAML_SP_ENTITY_ID, "", "Service provider entity ID"),
    Setting::text(SAML_SP_ACS_URL, "", "Service provider callback URL"),
    Setting::text(SAML_SP_X509_CERT, "", "Service provider certificate"),
    Setting::secret(SAML_SP_PRIVATE_KEY, "Service provider private key"),
    Setting::text(SAML_IDP_ENTITY_ID, "", "Identity provider entity ID"),
    Setting::text(SAML_IDP_SSO_URL, "", "Identity provider sign-in URL"),
    Setting::text(SAML_IDP_X509_CERT, "", "Identity provider certificate"),
    Setting::text(SAML_IDP_METADATA_URL, "", "Identity provider metadata URL"),
    Setting::bool(
        SAML_WANT_ASSERTIONS_SIGNED,
        true,
        "Require a signed assertion",
    ),
    Setting::int(
        SAML_CLOCK_SKEW_SECONDS,
        "120",
        "Clock difference allowed in seconds",
    )
    .range(0, 3600),
    Setting::text(SAML_ADMIN_GROUP, "", "Group that grants administrator"),
    Setting::text(
        SAML_ADMIN_EMAILS,
        "",
        "E-mail addresses that grant administrator",
    ),
];

pub const SCIM_SETTINGS: &[Setting] = &[
    Setting::bool(SCIM_ENABLED, false, "SCIM user provisioning is on"),
    Setting::secret(SCIM_BEARER_TOKEN, "SCIM bearer token"),
];

pub const SSO_PAGE: &[&str] = &[AUTH_METHOD];

pub const OIDC_PAGE: &[&str] = &[
    AUTH_METHOD,
    OIDC_ISSUER,
    OIDC_CLIENT_ID,
    OIDC_CLIENT_SECRET,
    OIDC_REDIRECT_URI,
    OIDC_SCOPES,
    OIDC_USERNAME_CLAIM,
    OIDC_FULL_NAME_CLAIM,
    OIDC_EMAIL_CLAIM,
    OIDC_GROUPS_CLAIM,
    OIDC_ADMIN_GROUP,
    OIDC_ADMIN_EMAILS,
    OIDC_POST_LOGOUT_REDIRECT_URI,
    OIDC_ROLE_GROUP_MAP,
    OIDC_ROLE_SYNC_MODE,
    OIDC_NEVER_REVOKE_USER_IDS,
    OIDC_METADATA_FETCH_TIMEOUT,
    OIDC_METADATA_RETRY_ATTEMPTS,
    OIDC_METADATA_RETRY_DELAY,
    OIDC_DNS_RESOLUTION_STRATEGY,
    OIDC_IP_CACHE_TTL,
    OIDC_METADATA_REFRESH_INTERVAL,
    OIDC_USE_IP_DIRECTLY,
    OIDC_USE_DOCKER_INTERNAL,
];

pub const LDAP_PAGE: &[&str] = &[
    AUTH_METHOD,
    LDAP_HOST,
    LDAP_PORT,
    LDAP_USE_SSL,
    LDAP_USE_TLS,
    LDAP_BIND_DN,
    LDAP_BIND_PASSWORD,
    LDAP_BASE_DN,
    LDAP_USER_DN,
    LDAP_USER_OBJECT_CLASS,
    LDAP_USER_LOGIN_ATTR,
    LDAP_USER_EMAIL_ATTR,
    LDAP_USER_FNAME_ATTR,
    LDAP_USER_LNAME_ATTR,
    LDAP_GROUP_DN,
    LDAP_GROUP_OBJECT_CLASS,
    LDAP_ADMIN_GROUP,
    LDAP_REQUIRED_GROUP,
    LDAP_TLS_CA_CERT_FILE,
    LDAP_TIMEOUT,
];

pub const AUTH_SETTING: Setting = Setting::choice(
    AUTH_METHOD,
    crate::auth_method::VALID,
    "local",
    "Sign-in method",
);

/// The value of a setting that this area did not declare itself, when that area is not in the program.
pub fn optional<T: twb_core::settings::FromSetting>(
    r: &Reader,
    key: &str,
    default: T,
) -> Result<T> {
    if r.registry().settings.contains_key(key) {
        r.setting::<T>(key)
    } else {
        Ok(default)
    }
}

/// The app web address without the last slash. Empty when not set.
pub fn app_base(r: &Reader) -> Result<String> {
    let value: String = r.setting("app_base_url")?;
    Ok(value.trim().trim_end_matches('/').to_owned())
}

/// The default hours of a new person, as `users` reads it.
pub fn default_hours(r: &Reader) -> i64 {
    r.query_row(
        "SELECT default_daily_working_hours FROM settings ORDER BY id LIMIT 1",
        [],
        |x| x.get::<_, i64>(0),
    )
    .ok()
    .unwrap_or(80_000)
}
