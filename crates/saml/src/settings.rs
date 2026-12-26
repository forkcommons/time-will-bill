//! SAML settings. The field names match the old program's `SAML_*` settings.

use std::fmt;
use std::time::SystemTime;

use saml_rs::ClockSkew;

use crate::error::Error;

/// SAML 2.0 service provider settings, with the old program's defaults.
///
/// The fields mirror the old program's `SAML_*` settings:
/// `SAML_SP_ENTITY_ID`, `SAML_SP_ACS_URL`, `SAML_SP_X509_CERT`,
/// `SAML_SP_PRIVATE_KEY`, `SAML_IDP_ENTITY_ID`, `SAML_IDP_SSO_URL`,
/// `SAML_IDP_X509_CERT`, `SAML_WANT_ASSERTIONS_SIGNED`,
/// `SAML_CLOCK_SKEW_SECONDS`, `SAML_ENABLED`.
///
/// Single logout needs two more URLs that the old program did not have:
/// [`Settings::sp_slo_url`] and [`Settings::idp_slo_url`].
#[derive(Clone)]
pub struct Settings {
    /// `SAML_ENABLED`. The caller also checks `AUTH_METHOD` with
    /// [`auth_includes_saml`] through [`Settings::is_enabled`].
    pub enabled: bool,
    /// The public base URL of the program (`APP_URL`). It is used to make
    /// default SP URLs when they are empty: `{base}/auth/saml/metadata` and
    /// `{base}/auth/saml/acs`.
    pub base_url: String,
    /// `SAML_SP_ENTITY_ID`. Empty means `{base_url}/auth/saml/metadata`.
    pub sp_entity_id: Option<String>,
    /// `SAML_SP_ACS_URL`. Empty means `{base_url}/auth/saml/acs`.
    pub sp_acs_url: Option<String>,
    /// URL of the program's single logout endpoint, shown in SP metadata.
    pub sp_slo_url: Option<String>,
    /// `SAML_SP_X509_CERT` (PEM or bare base64).
    pub sp_x509_cert: Option<String>,
    /// `SAML_SP_PRIVATE_KEY` (PEM, unencrypted).
    pub sp_private_key: Option<String>,
    /// `SAML_IDP_ENTITY_ID`.
    pub idp_entity_id: String,
    /// `SAML_IDP_SSO_URL`. It is used for both the Redirect and the POST
    /// AuthnRequest binding.
    pub idp_sso_url: String,
    /// URL of the IdP's single logout endpoint, shown in IdP metadata.
    pub idp_slo_url: Option<String>,
    /// `SAML_IDP_X509_CERT`, one or more trusted IdP signing certificates
    /// (PEM or bare base64). More than one allows certificate rotation.
    pub idp_x509_certs: Vec<String>,
    /// `SAML_WANT_ASSERTIONS_SIGNED`, default `true`. When true, every
    /// accepted assertion must carry its own verified signature. When false,
    /// a signature on the Response is also enough.
    pub want_assertions_signed: bool,
    /// Publish `AuthnRequestsSigned="true"` in [`sp_metadata`]. Set it to match
    /// the [`LoginOptions::sign`] value used by [`start_login`]. The old
    /// program sent unsigned requests; default `false`.
    ///
    /// [`sp_metadata`]: crate::sp_metadata
    /// [`LoginOptions::sign`]: crate::LoginOptions::sign
    /// [`start_login`]: crate::start_login
    pub sign_authn_requests: bool,
    /// `SAML_CLOCK_SKEW_SECONDS`, default 120.
    pub clock_skew_seconds: u64,
    /// Accept IdP-initiated logins (a Response with no `InResponseTo`).
    /// The old program accepted them; default `true`.
    pub allow_idp_initiated: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: String::new(),
            sp_entity_id: None,
            sp_acs_url: None,
            sp_slo_url: None,
            sp_x509_cert: None,
            sp_private_key: None,
            idp_entity_id: String::new(),
            idp_sso_url: String::new(),
            idp_slo_url: None,
            idp_x509_certs: Vec::new(),
            want_assertions_signed: true,
            sign_authn_requests: false,
            clock_skew_seconds: 120,
            allow_idp_initiated: true,
        }
    }
}

impl fmt::Debug for Settings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Settings")
            .field("enabled", &self.enabled)
            .field("base_url", &self.base_url)
            .field("sp_entity_id", &self.sp_entity_id)
            .field("sp_acs_url", &self.sp_acs_url)
            .field("sp_slo_url", &self.sp_slo_url)
            .field("sp_x509_cert", &self.sp_x509_cert.is_some())
            .field(
                "sp_private_key",
                &self.sp_private_key.as_ref().map(|_| "<redacted>"),
            )
            .field("idp_entity_id", &self.idp_entity_id)
            .field("idp_sso_url", &self.idp_sso_url)
            .field("idp_slo_url", &self.idp_slo_url)
            .field("idp_x509_certs", &self.idp_x509_certs.len())
            .field("want_assertions_signed", &self.want_assertions_signed)
            .field("sign_authn_requests", &self.sign_authn_requests)
            .field("clock_skew_seconds", &self.clock_skew_seconds)
            .field("allow_idp_initiated", &self.allow_idp_initiated)
            .finish()
    }
}

/// Same rule as the old program's `auth_includes_saml`.
///
/// `AUTH_METHOD` must be `saml` or `all` (after lowercasing and trimming).
/// Unknown values act as `local`, which does not include SAML.
pub fn auth_includes_saml(auth_method: &str) -> bool {
    let value = auth_method.trim().to_lowercase();
    matches!(value.as_str(), "saml" | "all")
}

impl Settings {
    /// `SAML_ENABLED` or `AUTH_METHOD` includes SAML.
    pub fn is_enabled(&self, auth_method: &str) -> bool {
        self.enabled || auth_includes_saml(auth_method)
    }

    pub(crate) fn sp_entity_id(&self) -> Result<String, Error> {
        resolve_url(
            &self.sp_entity_id,
            &self.base_url,
            "/auth/saml/metadata",
            "SAML_SP_ENTITY_ID",
        )
    }

    pub(crate) fn sp_acs_url(&self) -> Result<String, Error> {
        resolve_url(
            &self.sp_acs_url,
            &self.base_url,
            "/auth/saml/acs",
            "SAML_SP_ACS_URL",
        )
    }

    pub(crate) fn sp_slo_url(&self) -> Result<Option<String>, Error> {
        optional_trimmed(&self.sp_slo_url)
    }

    pub(crate) fn idp_slo_url(&self) -> Result<Option<String>, Error> {
        optional_trimmed(&self.idp_slo_url)
    }

    pub(crate) fn clock_skew(&self) -> Result<ClockSkew, Error> {
        let millis = i64::try_from(self.clock_skew_seconds)
            .map_err(|_| Error::Settings("SAML_CLOCK_SKEW_SECONDS is too large".into()))?
            .checked_mul(1000)
            .ok_or_else(|| Error::Settings("SAML_CLOCK_SKEW_SECONDS is too large".into()))?;
        Ok(ClockSkew::from_millis(-millis, millis))
    }

    pub(crate) fn check_idp_sso(&self) -> Result<(), Error> {
        if self.idp_entity_id.trim().is_empty() {
            return Err(Error::Settings("SAML_IDP_ENTITY_ID is required".into()));
        }
        if self.idp_sso_url.trim().is_empty() {
            return Err(Error::Settings("SAML_IDP_SSO_URL is required".into()));
        }
        Ok(())
    }

    pub(crate) fn check_idp_certs(&self) -> Result<Vec<String>, Error> {
        let certs: Vec<String> = self
            .idp_x509_certs
            .iter()
            .map(|cert| certificate_base64(cert))
            .filter(|cert| !cert.is_empty())
            .collect();
        if certs.is_empty() {
            return Err(Error::Settings(
                "SAML_IDP_X509_CERT is required to check a signature".into(),
            ));
        }
        Ok(certs)
    }
}

fn optional_trimmed(value: &Option<String>) -> Result<Option<String>, Error> {
    match value.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => Ok(Some(text.to_string())),
    }
}

fn resolve_url(
    explicit: &Option<String>,
    base_url: &str,
    suffix: &str,
    setting: &str,
) -> Result<String, Error> {
    if let Some(text) = explicit.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(text.to_string());
    }
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(Error::Settings(format!(
            "{setting} is empty and base_url is empty, so the URL cannot be made"
        )));
    }
    Ok(format!("{base}{suffix}"))
}

/// Convert a certificate in PEM or bare base64 form to compact base64 for
/// metadata. The certificate parser in saml-rs accepts both forms.
pub(crate) fn certificate_base64(raw: &str) -> String {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----"))
        .flat_map(|line| line.chars())
        .filter(|ch| !ch.is_whitespace())
        .collect()
}

/// A fixed clock for tests and for callers that need repeatable checks.
pub(crate) fn fixed_clock(now: SystemTime) -> impl Fn() -> SystemTime + Send + Sync + 'static {
    move || now
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_includes_saml_matches_the_old_program() {
        assert!(auth_includes_saml("saml"));
        assert!(auth_includes_saml("ALL"));
        assert!(auth_includes_saml(" saml "));
        assert!(!auth_includes_saml("local"));
        assert!(!auth_includes_saml("oidc"));
        assert!(!auth_includes_saml(""));
    }

    #[test]
    fn sp_urls_default_from_base_url() {
        let settings = Settings {
            base_url: "https://sp.example.test/".into(),
            ..Settings::default()
        };
        assert_eq!(
            settings.sp_entity_id().unwrap(),
            "https://sp.example.test/auth/saml/metadata"
        );
        assert_eq!(
            settings.sp_acs_url().unwrap(),
            "https://sp.example.test/auth/saml/acs"
        );
    }

    #[test]
    fn explicit_sp_urls_win_over_base_url() {
        let settings = Settings {
            base_url: "https://sp.example.test".into(),
            sp_entity_id: Some("urn:sp:custom".into()),
            sp_acs_url: Some("https://sp.example.test/custom-acs".into()),
            ..Settings::default()
        };
        assert_eq!(settings.sp_entity_id().unwrap(), "urn:sp:custom");
        assert_eq!(
            settings.sp_acs_url().unwrap(),
            "https://sp.example.test/custom-acs"
        );
    }

    #[test]
    fn missing_base_url_without_explicit_url_is_an_error() {
        let settings = Settings::default();
        assert!(matches!(settings.sp_acs_url(), Err(Error::Settings(_))));
    }

    #[test]
    fn certificate_pem_becomes_compact_base64() {
        let pem = "-----BEGIN CERTIFICATE-----\nMIIB\n  AgEA\n-----END CERTIFICATE-----\n";
        assert_eq!(certificate_base64(pem), "MIIBAgEA");
    }
}
