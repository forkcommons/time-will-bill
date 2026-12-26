//! SAML 2.0 service provider checks for Time Will Bill.
//!
//! This crate is the SAML part of the old program's `app/routes/auth_saml.py`
//! (login, response checks, metadata, attributes), plus single logout. It uses
//! only pure-Rust crates: no xmlsec1, no OpenSSL, no system libraries.
//!
//! The signature and XML checks come from [`saml_rs`]. This crate maps the old
//! program's `SAML_*` settings to it, pins the IdP certificates from those
//! settings, takes assertion data only from the element that was signed, and
//! asks the caller for a one-use store.
//!
//! Security policy (all responses):
//! - XML signatures: RSA-SHA256/384/512, SHA-256/384/512 digests, exclusive
//!   canonicalization, RSA keys of at least 2048 bits. SHA-1 is refused.
//! - A signature on the Response or on the Assertion is accepted. When
//!   [`Settings::want_assertions_signed`] is true (the old default), each
//!   assertion must have its own signature.
//! - Issuer, audience (required), recipient, destination, time window with
//!   [`Settings::clock_skew_seconds`], `InResponseTo`, and replay are checked.
//! - DOCTYPE and XML entities are refused; XML size, depth, and element count
//!   are limited.
//! - Encrypted assertions are decrypted when the SP certificate and private
//!   key are set.

mod error;
mod login;
mod logout;
mod settings;
mod store;

use std::time::SystemTime;

use saml_rs::{
    AcsEndpoint, AssertionSignaturePolicy, AudienceValidationPolicy, AuthnRequestSigningPolicy,
    CertificatePem, Credentials, EntityId, IdpDescriptor, MetadataTrustPolicy, NameIdFormat,
    PrivateKeyPem, ServiceProvider, SloEndpoint, SpConfig, SpValidationPolicy, X509Credential,
    XmlSignatureProfile,
};

pub use error::Error;
pub use login::{
    check_response, sp_metadata, start_login, Claims, Delivery, LoginOptions, LoginResult,
    RequestBinding, StartedLogin,
};
pub use logout::{
    check_logout_request, check_logout_response, respond_logout, start_logout, InboundLogout,
    LogoutOptions, LogoutResult, MessageInput, StartedLogout,
};
pub use settings::{auth_includes_saml, Settings};
pub use store::{MemoryStore, OneUseStore, StoreError};

/// Re-exported so the caller can store and restore a pending login between
/// the redirect and the ACS request. With the `serde` feature enabled on
/// saml-rs (it is enabled here), the snapshot implements `Serialize` and
/// `Deserialize`.
pub use saml_rs::PendingAuthnRequest;
pub use saml_rs::PendingAuthnRequestSnapshot;
pub use saml_rs::PendingLogoutRequest;
pub use saml_rs::PendingLogoutRequestSnapshot;
/// The underlying SAML error type, for callers that need the exact reason.
pub use saml_rs::SamlError;

/// The service provider and the identity provider built from one settings
/// value.
pub(crate) struct Context {
    pub(crate) sp: ServiceProvider,
    pub(crate) idp: IdpDescriptor,
    pub(crate) acs: saml_rs::EndpointUrl,
    pub(crate) sp_slo: Option<saml_rs::EndpointUrl>,
}

/// Build the SP configuration, optionally with a signed-AuthnRequest policy
/// and with SLO endpoint when configured.
pub(crate) fn build_sp(
    settings: &Settings,
    sign_authn_requests: bool,
    now: SystemTime,
) -> Result<
    (
        ServiceProvider,
        saml_rs::EndpointUrl,
        Option<saml_rs::EndpointUrl>,
    ),
    Error,
> {
    let sp_entity = settings.sp_entity_id()?;
    let acs_url = settings.sp_acs_url()?;
    let acs = AcsEndpoint::post(acs_url)?.with_default();

    let mut credentials = Credentials::default();
    let cert = settings
        .sp_x509_cert
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let key = settings
        .sp_private_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match (cert, key) {
        (Some(cert), Some(key)) => {
            let cert = CertificatePem::new(cert);
            let key = PrivateKeyPem::new(key);
            credentials = Credentials::signing(cert.clone(), key.clone())
                .with_decryption_credential(X509Credential::new(cert, key));
        }
        (Some(cert), None) => {
            credentials =
                credentials.with_additional_signing_certificate(CertificatePem::new(cert));
        }
        (None, Some(_)) => {
            return Err(Error::Settings(
                "SAML_SP_PRIVATE_KEY is set without SAML_SP_X509_CERT".into(),
            ));
        }
        (None, None) => {}
    }

    let mut policy = SpValidationPolicy::default();
    policy.assertion_signatures = if settings.want_assertions_signed {
        AssertionSignaturePolicy::RequireSigned
    } else {
        AssertionSignaturePolicy::AllowUnsigned
    };
    policy.xml_signatures = XmlSignatureProfile::StrictRsaSha2;
    policy.audience = AudienceValidationPolicy::RequireRestriction;
    policy.authn_request_signing = if sign_authn_requests {
        AuthnRequestSigningPolicy::Sign
    } else {
        AuthnRequestSigningPolicy::DoNotSign
    };

    let mut builder = SpConfig::builder(EntityId::try_new(sp_entity)?, acs.clone())
        .name_id_format(NameIdFormat::EmailAddress)
        .credentials(credentials)
        .validation(policy);
    let sp_slo_url = settings.sp_slo_url()?;
    let sp_slo = match &sp_slo_url {
        Some(url) => {
            let redirect = SloEndpoint::redirect(url.clone())?;
            let location = redirect.location().clone();
            builder = builder
                .slo_endpoint(redirect)
                .slo_endpoint(SloEndpoint::post(url.clone())?);
            Some(location)
        }
        None => None,
    };
    let config = builder.build()?;
    let sp = ServiceProvider::new(config).with_clock(settings::fixed_clock(now));
    let acs = acs.location().clone();
    Ok((sp, acs, sp_slo))
}

/// Build the IdP descriptor from the old program's settings (entity ID, SSO
/// URL, signing certificate(s), optional logout URL).
///
/// The metadata document is made here from trusted settings, then parsed by
/// saml-rs with [`MetadataTrustPolicy::Unverified`]: trust comes from the
/// pinned certificate(s), not from the XML.
pub(crate) fn build_context(
    settings: &Settings,
    sign_authn_requests: bool,
    now: SystemTime,
) -> Result<Context, Error> {
    settings.check_idp_sso()?;
    let certs: Vec<String> = settings
        .idp_x509_certs
        .iter()
        .map(|cert| settings::certificate_base64(cert))
        .filter(|cert| !cert.is_empty())
        .collect();
    let (sp, acs, sp_slo) = build_sp(settings, sign_authn_requests, now)?;

    let metadata = build_idp_metadata(settings, &certs)?;
    let idp_entity = settings.idp_entity_id.trim().to_string();
    let idp = IdpDescriptor::from_metadata_xml(
        EntityId::try_new(idp_entity)?,
        &metadata,
        MetadataTrustPolicy::Unverified,
    )?;

    Ok(Context {
        sp,
        idp,
        acs,
        sp_slo,
    })
}

fn build_idp_metadata(settings: &Settings, certs: &[String]) -> Result<String, Error> {
    let entity = escape_xml(settings.idp_entity_id.trim());
    let sso = escape_xml(settings.idp_sso_url.trim());
    let idp_slo = settings.idp_slo_url()?;
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(
        "<md:EntityDescriptor xmlns:md=\"urn:oasis:names:tc:SAML:2.0:metadata\" entityID=\"",
    );
    xml.push_str(&entity);
    xml.push_str("\"><md:IDPSSODescriptor protocolSupportEnumeration=\"urn:oasis:names:tc:SAML:2.0:protocol\">");
    for cert in certs {
        xml.push_str("<md:KeyDescriptor use=\"signing\"><ds:KeyInfo xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\"><ds:X509Data><ds:X509Certificate>");
        xml.push_str(&escape_xml(cert));
        xml.push_str("</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor>");
    }
    if let Some(slo) = idp_slo {
        xml.push_str("<md:SingleLogoutService Binding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect\" Location=\"");
        xml.push_str(&escape_xml(&slo));
        xml.push_str("\"/><md:SingleLogoutService Binding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST\" Location=\"");
        xml.push_str(&escape_xml(&slo));
        xml.push_str("\"/>");
    }
    xml.push_str("<md:SingleSignOnService Binding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect\" Location=\"");
    xml.push_str(&sso);
    xml.push_str("\"/><md:SingleSignOnService Binding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST\" Location=\"");
    xml.push_str(&sso);
    xml.push_str("\"/></md:IDPSSODescriptor></md:EntityDescriptor>");
    Ok(xml)
}

fn escape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}
