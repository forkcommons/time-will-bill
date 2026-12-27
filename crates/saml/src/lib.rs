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
//! - XML signatures: RSA-SHA256/384/512 or ECDSA-SHA256/384/512 (P-256,
//!   P-384, P-521), SHA-256/384/512 digests, exclusive canonicalization.
//!   RSA keys of at least 2048 bits. SHA-1 and every other algorithm are refused.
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

/// The XML-DSig, XML-Enc and SAML assertion namespaces.
const DSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const XMLENC_NS: &str = "http://www.w3.org/2001/04/xmlenc#";
const ASSERTION_NS: &str = "urn:oasis:names:tc:SAML:2.0:assertion";
const RSA_SHA2: &[&str] = &[
    "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256",
    "http://www.w3.org/2001/04/xmldsig-more#rsa-sha384",
    "http://www.w3.org/2001/04/xmldsig-more#rsa-sha512",
];
const ECDSA_SHA2: &[&str] = &[
    "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256",
    "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha384",
    "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha512",
];
const SHA2_DIGESTS: &[&str] = &[
    "http://www.w3.org/2001/04/xmlenc#sha256",
    "http://www.w3.org/2001/04/xmldsig-more#sha384",
    "http://www.w3.org/2001/04/xmlenc#sha512",
];
const EXCLUSIVE_C14N: &[&str] = &[
    "http://www.w3.org/2001/10/xml-exc-c14n#",
    "http://www.w3.org/2001/10/xml-exc-c14n#WithComments",
];
const ENVELOPED_TRANSFORM: &str = "http://www.w3.org/2000/09/xmldsig#enveloped-signature";

fn unsupported_algorithm() -> Error {
    Error::Saml(saml_rs::SamlError::AlgorithmUnsupported)
}

fn unreadable_encrypted() -> Error {
    Error::Saml(saml_rs::SamlError::Unsupported(
        "an encrypted part could not be read for the algorithm check".into(),
    ))
}

/// Checks every signature, digest, canonicalization and transform algorithm in one readable
/// document. Returns true when an ECDSA-SHA2 signature method was found.
fn scan_document(doc: &roxmltree::Document<'_>) -> Result<bool, Error> {
    let mut ecdsa = false;
    for node in doc.descendants().filter(|node| node.is_element()) {
        if node.tag_name().namespace() != Some(DSIG_NS) {
            continue;
        }
        match node.tag_name().name() {
            "SignatureMethod" => {
                let Some(algorithm) = node.attribute("Algorithm") else {
                    return Err(unsupported_algorithm());
                };
                if ECDSA_SHA2.contains(&algorithm) {
                    ecdsa = true;
                } else if !RSA_SHA2.contains(&algorithm) {
                    return Err(unsupported_algorithm());
                }
            }
            "DigestMethod" => {
                let Some(algorithm) = node.attribute("Algorithm") else {
                    return Err(unsupported_algorithm());
                };
                if !SHA2_DIGESTS.contains(&algorithm) {
                    return Err(unsupported_algorithm());
                }
            }
            "CanonicalizationMethod" => {
                let Some(algorithm) = node.attribute("Algorithm") else {
                    return Err(unsupported_algorithm());
                };
                if !EXCLUSIVE_C14N.contains(&algorithm) {
                    return Err(unsupported_algorithm());
                }
            }
            "Transform" => {
                let Some(algorithm) = node.attribute("Algorithm") else {
                    return Err(unsupported_algorithm());
                };
                if !EXCLUSIVE_C14N.contains(&algorithm) && algorithm != ENVELOPED_TRANSFORM {
                    return Err(unsupported_algorithm());
                }
            }
            _ => {}
        }
    }
    Ok(ecdsa)
}

/// Choose the signature profile of one inbound SAML message.
///
/// RSA-only messages keep the strict RSA-SHA2 profile. A message with an
/// ECDSA-SHA2 signature uses the provider's wider profile, but only after this
/// scan has found every signature, digest, canonicalization and transform
/// algorithm inside the allowed SHA-2 and exclusive-canonicalization set. The
/// decrypted content of an encrypted assertion is scanned in the same way, so
/// a weak algorithm inside the encrypted part never reaches the provider.
pub(crate) fn profile_for(
    settings: &Settings,
    xml: Option<&str>,
) -> Result<XmlSignatureProfile, Error> {
    let Some(xml) = xml else {
        return Ok(XmlSignatureProfile::StrictRsaSha2);
    };
    // Malformed XML, DOCTYPE and entities are refused by saml-rs under the
    // strict profile; only a readable document is scanned here.
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return Ok(XmlSignatureProfile::StrictRsaSha2);
    };
    let outer_ecdsa = scan_document(&doc)?;
    let encrypted_ecdsa = scan_encrypted_content(settings, xml)?;
    let ecdsa = outer_ecdsa || encrypted_ecdsa;
    if ecdsa {
        Ok(XmlSignatureProfile::ExcludeWeakAlgorithms)
    } else {
        Ok(XmlSignatureProfile::StrictRsaSha2)
    }
}

/// True when the document has an `EncryptedData` that is the payload of an
/// `EncryptedAssertion` and has not been decrypted yet.
fn has_encrypted_assertion(xml: &str) -> bool {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return false;
    };
    doc.descendants().any(|node| {
        node.is_element()
            && node.tag_name().namespace() == Some(XMLENC_NS)
            && node.tag_name().name() == "EncryptedData"
            && node.parent_element().is_some_and(|parent| {
                parent.tag_name().namespace() == Some(ASSERTION_NS)
                    && parent.tag_name().name() == "EncryptedAssertion"
            })
    })
}

/// Scans the algorithms inside an assertion that arrived encrypted, and says
/// whether its signatures use ECDSA-SHA2. Returns false when there is no
/// encrypted assertion.
///
/// The outer scan reads only the bytes before decryption, so the provider's
/// wider ECDSA profile would also allow a SHA-1 or other weak signature on the
/// assertion that saml-rs decrypts and verifies itself. This opens the
/// encrypted assertion with the service provider's own key and applies the
/// same algorithm allow-list to the decrypted XML: every signature, digest,
/// canonicalization and transform there must be RSA-SHA2 or ECDSA-SHA2 (with
/// SHA-2 digests and exclusive canonicalization).
///
/// Without the service provider's certificate and private key, saml-rs cannot
/// decrypt the assertion and refuses the message itself, so there is nothing
/// to scan here. A part that cannot be read is refused.
fn scan_encrypted_content(settings: &Settings, xml: &str) -> Result<bool, Error> {
    if !has_encrypted_assertion(xml) {
        return Ok(false);
    }
    let cert = settings
        .sp_x509_cert
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let key_pem = settings
        .sp_private_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let (Some(_cert), Some(key_pem)) = (cert, key_pem) else {
        return Ok(false);
    };
    saml_rs::initialize_crypto_provider().map_err(Error::Saml)?;
    let key = bergshamra::keys::loader::load_pem_auto(key_pem.as_bytes(), None)
        .map_err(|_| unreadable_encrypted())?;
    let mut manager = bergshamra::KeysManager::new();
    manager.add_key(key);
    let context = bergshamra::EncContext::new(manager)
        .with_max_pbkdf2_iterations(0)
        .with_disable_cipher_reference(true);
    let mut current = xml.to_owned();
    for _ in 0..16 {
        if !has_encrypted_assertion(&current) {
            break;
        }
        current = bergshamra::decrypt(&context, &current).map_err(|_| unreadable_encrypted())?;
    }
    if has_encrypted_assertion(&current) {
        return Err(unreadable_encrypted());
    }
    let doc = roxmltree::Document::parse(&current).map_err(|_| unreadable_encrypted())?;
    scan_document(&doc)
}

/// Build the SP configuration, optionally with a signed-AuthnRequest policy
/// and with SLO endpoint when configured.
pub(crate) fn build_sp(
    settings: &Settings,
    sign_authn_requests: bool,
    now: SystemTime,
    profile: XmlSignatureProfile,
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
    policy.xml_signatures = profile;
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
    profile: XmlSignatureProfile,
) -> Result<Context, Error> {
    settings.check_idp_sso()?;
    let certs: Vec<String> = settings
        .idp_x509_certs
        .iter()
        .map(|cert| settings::certificate_base64(cert))
        .filter(|cert| !cert.is_empty())
        .collect();
    let (sp, acs, sp_slo) = build_sp(settings, sign_authn_requests, now, profile)?;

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
