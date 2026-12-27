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

use std::collections::{HashMap, HashSet};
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
const PROTOCOL_NS: &str = "urn:oasis:names:tc:SAML:2.0:protocol";
const DSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const XMLENC_NS: &str = "http://www.w3.org/2001/04/xmlenc#";
const ASSERTION_NS: &str = "urn:oasis:names:tc:SAML:2.0:assertion";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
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
/// tree. Returns true when an ECDSA-SHA2 signature method was found.
fn scan_subtree(node: roxmltree::Node<'_, '_>) -> Result<bool, Error> {
    let mut ecdsa = false;
    for node in node.descendants().filter(|node| node.is_element()) {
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

fn scan_document(doc: &roxmltree::Document<'_>) -> Result<bool, Error> {
    scan_subtree(doc.root_element())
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
    let encrypted_ecdsa = scan_encrypted_content(settings, &doc)?;
    let ecdsa = outer_ecdsa || encrypted_ecdsa;
    if ecdsa {
        Ok(XmlSignatureProfile::ExcludeWeakAlgorithms)
    } else {
        Ok(XmlSignatureProfile::StrictRsaSha2)
    }
}

fn is_xmlenc(node: &roxmltree::Node<'_, '_>, name: &str) -> bool {
    node.is_element()
        && node.tag_name().namespace() == Some(XMLENC_NS)
        && node.tag_name().name() == name
}

fn is_assertion(node: &roxmltree::Node<'_, '_>, name: &str) -> bool {
    node.is_element()
        && node.tag_name().namespace() == Some(ASSERTION_NS)
        && node.tag_name().name() == name
}

fn is_xml_whitespace(text: &str) -> bool {
    text.bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
}

/// Refuses any encrypted content in a message that does not follow the one
/// closed rule: at most one `EncryptedData`, directly inside the one allowed
/// wrapper element that is a direct child of the document root, with a
/// decrypted value that is exactly one well-formed expected element.
///
/// The wrapper is decrypted the way saml-rs decrypts it (only that wrapper, not
/// the whole document), so a decoy elsewhere in the message can never stand in
/// for the encrypted value the provider actually verifies.
///
/// The outer scan reads only the bytes before decryption, so the provider's
/// wider ECDSA profile would also allow a SHA-1 or other weak signature on the
/// assertion that saml-rs decrypts and verifies itself. This opens the
/// encrypted assertion with the service provider's own key and applies the
/// same algorithm allow-list to the parsed tree of the decrypted element.
///
/// Without the service provider's certificate and private key, saml-rs cannot
/// decrypt the assertion and refuses the message itself, so there is nothing
/// to scan here. A part that cannot be read is refused.
fn scan_encrypted_content(
    settings: &Settings,
    doc: &roxmltree::Document<'_>,
) -> Result<bool, Error> {
    let encrypted: Vec<_> = doc
        .descendants()
        .filter(|node| is_xmlenc(node, "EncryptedData"))
        .collect();
    if encrypted.is_empty() {
        return Ok(false);
    }
    if encrypted.len() != 1 {
        return Err(unsupported_algorithm());
    }
    let encrypted = encrypted[0];
    let root = doc.root_element();
    if root.tag_name().namespace() != Some(PROTOCOL_NS) {
        return Err(unsupported_algorithm());
    }
    let (wrapper_name, allowed_plaintext): (&str, &[&str]) = match root.tag_name().name() {
        "Response" => ("EncryptedAssertion", &["Assertion"]),
        "LogoutRequest" => ("EncryptedID", &["NameID", "BaseID"]),
        "LogoutResponse" => return Err(unsupported_algorithm()),
        _ => return Err(unsupported_algorithm()),
    };
    let wrappers: Vec<_> = doc
        .descendants()
        .filter(|node| is_assertion(node, wrapper_name))
        .collect();
    if wrappers.len() != 1 {
        return Err(unsupported_algorithm());
    }
    let wrapper = wrappers[0];
    if wrapper.parent_element() != Some(root) || encrypted.parent_element() != Some(wrapper) {
        return Err(unsupported_algorithm());
    }
    // The wrapper must have the same shape saml-rs accepts: the one
    // EncryptedData first, then only EncryptedKey elements after it.
    let mut peer_keys = 0usize;
    let mut seen_data = false;
    for child in wrapper.children() {
        match child.node_type() {
            roxmltree::NodeType::Element if child == encrypted => {
                if seen_data || peer_keys > 0 {
                    return Err(unsupported_algorithm());
                }
                seen_data = true;
            }
            roxmltree::NodeType::Element if is_xmlenc(&child, "EncryptedKey") && seen_data => {
                peer_keys += 1;
            }
            roxmltree::NodeType::Element => return Err(unsupported_algorithm()),
            roxmltree::NodeType::Text => {
                if !child.text().is_some_and(is_xml_whitespace) {
                    return Err(unsupported_algorithm());
                }
            }
            roxmltree::NodeType::Comment | roxmltree::NodeType::PI => {}
            roxmltree::NodeType::Root => return Err(unsupported_algorithm()),
        }
    }
    if !seen_data {
        return Err(unsupported_algorithm());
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

    // Any peer EncryptedKey outside the wrapper that a RetrievalMethod names
    // is included beside the wrapper in the synthetic document, as saml-rs
    // copies a shared key into the wrapper before decrypting it.
    let external_keys: Vec<_> = doc
        .descendants()
        .filter(|node| {
            is_xmlenc(node, "EncryptedKey") && !node.ancestors().any(|ancestor| ancestor == wrapper)
        })
        .collect();
    let synthetic =
        build_decryption_document(wrapper, &external_keys).ok_or_else(unreadable_encrypted)?;
    let decrypted =
        bergshamra::decrypt(&context, &synthetic).map_err(|_| unreadable_encrypted())?;
    let decrypted_doc =
        roxmltree::Document::parse(&decrypted).map_err(|_| unreadable_encrypted())?;
    let decrypted_root = decrypted_doc.root_element();
    let mut decrypted_wrapper = None;
    for child in decrypted_root.children() {
        match child.node_type() {
            roxmltree::NodeType::Element if is_assertion(&child, wrapper_name) => {
                if decrypted_wrapper.is_some() {
                    return Err(unsupported_algorithm());
                }
                decrypted_wrapper = Some(child);
            }
            roxmltree::NodeType::Element if is_xmlenc(&child, "EncryptedKey") => {}
            roxmltree::NodeType::Element => return Err(unsupported_algorithm()),
            roxmltree::NodeType::Text => {
                if !child.text().is_some_and(is_xml_whitespace) {
                    return Err(unsupported_algorithm());
                }
            }
            roxmltree::NodeType::Comment | roxmltree::NodeType::PI | roxmltree::NodeType::Root => {
                return Err(unsupported_algorithm())
            }
        }
    }
    let Some(decrypted_wrapper) = decrypted_wrapper else {
        return Err(unsupported_algorithm());
    };
    // The decrypted value must be exactly one well-formed element of the
    // expected kind, with no other element, text, comment or processing
    // instruction beside it. Peer EncryptedKey elements of the wrapper itself
    // stay allowed after it.
    let mut elements = decrypted_wrapper.children().filter(|c| c.is_element());
    let Some(plaintext) = elements.next() else {
        return Err(unsupported_algorithm());
    };
    if plaintext.tag_name().namespace() != Some(ASSERTION_NS)
        || !allowed_plaintext.contains(&plaintext.tag_name().name())
    {
        return Err(unsupported_algorithm());
    }
    let mut trailing_keys = 0usize;
    for element in elements {
        if is_xmlenc(&element, "EncryptedKey") {
            trailing_keys += 1;
        } else {
            return Err(unsupported_algorithm());
        }
    }
    if trailing_keys != peer_keys {
        return Err(unsupported_algorithm());
    }
    for child in decrypted_wrapper.children() {
        match child.node_type() {
            roxmltree::NodeType::Text => {
                if !child.text().is_some_and(is_xml_whitespace) {
                    return Err(unsupported_algorithm());
                }
            }
            roxmltree::NodeType::Comment | roxmltree::NodeType::PI | roxmltree::NodeType::Root => {
                return Err(unsupported_algorithm())
            }
            _ => {}
        }
    }
    if plaintext
        .descendants()
        .any(|node| is_xmlenc(&node, "EncryptedData"))
    {
        return Err(unsupported_algorithm());
    }
    scan_subtree(plaintext)
}

/// Serializes one encrypted wrapper and any outside peer keys into a small
/// standalone document for `bergshamra::decrypt`, using synthetic namespace
/// prefixes for the wrapper's own elements while keeping all namespace
/// bindings in scope at the wrapper for the decrypted plaintext.
fn build_decryption_document(
    wrapper: roxmltree::Node<'_, '_>,
    external_keys: &[roxmltree::Node<'_, '_>],
) -> Option<String> {
    let mut prefixes: HashMap<String, String> = HashMap::new();
    let mut used: HashSet<String> = wrapper
        .namespaces()
        .filter_map(|ns| ns.name().map(str::to_owned))
        .collect();
    used.insert("xml".to_owned());
    collect_uris(wrapper, &mut prefixes, &mut used);
    for key in external_keys {
        collect_uris(*key, &mut prefixes, &mut used);
    }
    let mut out = String::new();
    out.push_str("<twb-wrap");
    let mut declared: Vec<(&String, &String)> = prefixes
        .iter()
        .filter(|(uri, _)| uri.as_str() != XML_NS)
        .collect();
    declared.sort_by(|a, b| a.1.cmp(b.1));
    for (uri, prefix) in declared {
        out.push_str(" xmlns:");
        out.push_str(prefix);
        out.push_str("=\"");
        out.push_str(&escape_xml_attr(uri));
        out.push('"');
    }
    out.push('>');
    let default_active = wrapper
        .namespaces()
        .any(|ns| ns.name().is_none() && !ns.uri().is_empty());
    serialize_element(wrapper, &prefixes, true, default_active, &mut out);
    for key in external_keys {
        serialize_element(*key, &prefixes, false, false, &mut out);
    }
    out.push_str("</twb-wrap>");
    Some(out)
}

fn collect_uris(
    node: roxmltree::Node<'_, '_>,
    prefixes: &mut HashMap<String, String>,
    used: &mut HashSet<String>,
) {
    for element in node.descendants().filter(|n| n.is_element()) {
        if let Some(uri) = element.tag_name().namespace() {
            allocate_prefix(uri, prefixes, used);
        }
        for attribute in element.attributes() {
            if let Some(uri) = attribute.namespace() {
                allocate_prefix(uri, prefixes, used);
            }
        }
    }
}

fn allocate_prefix(uri: &str, prefixes: &mut HashMap<String, String>, used: &mut HashSet<String>) {
    if uri == XML_NS || prefixes.contains_key(uri) {
        return;
    }
    let mut index = 0usize;
    loop {
        let candidate = format!("twb{index}");
        if used.insert(candidate.clone()) {
            prefixes.insert(uri.to_owned(), candidate);
            return;
        }
        index += 1;
    }
}

fn write_qname(
    namespace: Option<&str>,
    local: &str,
    prefixes: &HashMap<String, String>,
    out: &mut String,
) {
    if namespace == Some(XML_NS) {
        out.push_str("xml:");
    } else if let Some(uri) = namespace {
        if let Some(prefix) = prefixes.get(uri) {
            out.push_str(prefix);
            out.push(':');
        }
    }
    out.push_str(local);
}

fn serialize_element(
    node: roxmltree::Node<'_, '_>,
    prefixes: &HashMap<String, String>,
    include_in_scope_bindings: bool,
    default_active: bool,
    out: &mut String,
) {
    out.push('<');
    write_qname(
        node.tag_name().namespace(),
        node.tag_name().name(),
        prefixes,
        out,
    );
    let mut has_default_binding = false;
    if include_in_scope_bindings {
        for ns in node.namespaces() {
            match ns.name() {
                Some(prefix) => {
                    out.push_str(" xmlns:");
                    out.push_str(prefix);
                    out.push_str("=\"");
                    out.push_str(&escape_xml_attr(ns.uri()));
                    out.push('"');
                }
                None => {
                    has_default_binding = true;
                    out.push_str(" xmlns=\"");
                    out.push_str(&escape_xml_attr(ns.uri()));
                    out.push('"');
                }
            }
        }
    }
    let child_default_active = default_active || has_default_binding;
    if node.tag_name().namespace().is_none() && child_default_active {
        out.push_str(" xmlns=\"\"");
    }
    for attribute in node.attributes() {
        out.push(' ');
        write_qname(attribute.namespace(), attribute.name(), prefixes, out);
        out.push_str("=\"");
        out.push_str(&escape_xml_attr(attribute.value()));
        out.push('"');
    }
    out.push('>');
    let child_default_active = if node.tag_name().namespace().is_none() && child_default_active {
        false
    } else {
        child_default_active
    };
    for child in node.children() {
        match child.node_type() {
            roxmltree::NodeType::Element => {
                serialize_element(child, prefixes, false, child_default_active, out);
            }
            roxmltree::NodeType::Text => {
                out.push_str(&escape_xml_text(child.text().unwrap_or("")));
            }
            roxmltree::NodeType::Comment | roxmltree::NodeType::PI | roxmltree::NodeType::Root => {}
        }
    }
    out.push_str("</");
    write_qname(
        node.tag_name().namespace(),
        node.tag_name().name(),
        prefixes,
        out,
    );
    out.push('>');
}

fn escape_xml_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_xml_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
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
