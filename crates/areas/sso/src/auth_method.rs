//! The old `AUTH_METHOD` rules (`app/utils/auth_method.py`): none | local | oidc | ldap | saml | both | all.

pub const VALID: &[&str] = &["none", "local", "oidc", "ldap", "saml", "both", "all"];

pub fn normalize(raw: Option<&str>) -> &'static str {
    let value = raw.unwrap_or("local").trim().to_lowercase();
    VALID
        .iter()
        .copied()
        .find(|valid| *valid == value)
        .unwrap_or("local")
}

pub fn auth_includes_local(method: Option<&str>) -> bool {
    matches!(normalize(method), "local" | "both" | "all")
}

pub fn auth_includes_oidc(method: Option<&str>) -> bool {
    matches!(normalize(method), "oidc" | "both" | "all")
}

pub fn auth_includes_ldap(method: Option<&str>) -> bool {
    matches!(normalize(method), "ldap" | "all")
}

pub fn auth_includes_saml(method: Option<&str>) -> bool {
    matches!(normalize(method), "saml" | "all")
}

/// True when the form should collect a password (local, ldap, or combined modes).
pub fn requires_password_form(method: Option<&str>) -> bool {
    matches!(normalize(method), "local" | "both" | "ldap" | "all")
}

/// True only for AUTH_METHOD=none (trusted environments). SSO-only modes never passwordless.
pub fn allows_passwordless_login(method: Option<&str>) -> bool {
    normalize(method) == "none"
}

/// The forgot-password link when any local-password account may exist.
pub fn forgot_password_available(method: Option<&str>) -> bool {
    auth_includes_local(method)
}

/// LDAP auth is active for this AUTH_METHOD (same as the old Config LDAP_ENABLED).
pub fn ldap_enabled_from_auth_method(method: Option<&str>) -> bool {
    auth_includes_ldap(method)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_auth_methods_act_as_local() {
        assert_eq!(normalize(None), "local");
        assert_eq!(normalize(Some("")), "local");
        assert_eq!(normalize(Some(" LDAP ")), "ldap");
        assert_eq!(normalize(Some("nonsense")), "local");
    }

    #[test]
    fn auth_method_includes_follow_the_old_table() {
        assert!(auth_includes_local(Some("local")));
        assert!(auth_includes_local(Some("both")));
        assert!(auth_includes_local(Some("all")));
        assert!(!auth_includes_local(Some("oidc")));
        assert!(auth_includes_oidc(Some("oidc")));
        assert!(auth_includes_oidc(Some("both")));
        assert!(auth_includes_oidc(Some("all")));
        assert!(!auth_includes_oidc(Some("ldap")));
        assert!(auth_includes_ldap(Some("ldap")));
        assert!(auth_includes_ldap(Some("all")));
        assert!(!auth_includes_ldap(Some("both")));
        assert!(auth_includes_saml(Some("saml")));
        assert!(auth_includes_saml(Some("all")));
        assert!(!auth_includes_saml(Some("ldap")));
    }

    #[test]
    fn password_form_and_passwordless_follow_the_old_rules() {
        for method in ["local", "both", "ldap", "all"] {
            assert!(requires_password_form(Some(method)), "{method}");
        }
        for method in ["none", "oidc", "saml"] {
            assert!(!requires_password_form(Some(method)), "{method}");
        }
        assert!(allows_passwordless_login(Some("none")));
        assert!(!allows_passwordless_login(Some("oidc")));
        assert!(forgot_password_available(Some("both")));
        assert!(!forgot_password_available(Some("ldap")));
    }

    #[test]
    fn ldap_enabled_matches_ldap_or_all() {
        assert!(ldap_enabled_from_auth_method(Some("ldap")));
        assert!(ldap_enabled_from_auth_method(Some("all")));
        assert!(!ldap_enabled_from_auth_method(Some("local")));
    }
}
