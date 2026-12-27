//! Review rev24 proofs: the encrypted part is read by the closed rule (at most
//! one EncryptedData, only inside one allowed wrapper that is a direct child of
//! the root, decrypted text exactly one expected element) and the algorithms
//! are checked on the parsed tree that saml-rs verifies.
use std::fs;
use std::time::{Duration, SystemTime};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use twb_saml::{
    check_logout_request, check_response, MemoryStore, MessageInput, PendingAuthnRequest,
    PendingAuthnRequestSnapshot, Settings,
};

const IDP_ENTITY: &str = "https://idp.example.test/metadata";
const SP_ACS: &str = "https://sp.example.test/auth/saml/acs";
const SP_SLO: &str = "https://sp.example.test/auth/saml/slo";

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_478_400)
}

fn data(name: &str) -> String {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("cannot read {path}: {err}"))
}

fn settings() -> Settings {
    Settings {
        base_url: "https://sp.example.test".into(),
        sp_slo_url: Some(SP_SLO.into()),
        sp_x509_cert: Some(data("sp_cert.pem")),
        sp_private_key: Some(data("sp_key.pem")),
        idp_entity_id: IDP_ENTITY.into(),
        idp_sso_url: "https://idp.example.test/sso".into(),
        idp_slo_url: Some("https://idp.example.test/slo".into()),
        idp_x509_certs: vec![data("idp_cert.pem"), data("idp_ecdsa_cert.pem")],
        ..Settings::default()
    }
}

fn pending(request_id: &str) -> PendingAuthnRequest {
    let mut snapshot = PendingAuthnRequestSnapshot::new(request_id, IDP_ENTITY, "post", SP_ACS);
    snapshot.acs_is_default = true;
    PendingAuthnRequest::from_snapshot(snapshot).expect("pending snapshot")
}

fn check_xml(xml: &str, request_id: &str) -> Result<twb_saml::LoginResult, twb_saml::Error> {
    let fields = vec![("SAMLResponse".to_string(), STANDARD.encode(xml.as_bytes()))];
    let mut store = MemoryStore::at_fixed(now());
    check_response(
        &settings(),
        Some(&pending(request_id)),
        &fields,
        &mut store,
        now(),
    )
}

fn check(name: &str, request_id: &str) -> Result<twb_saml::LoginResult, twb_saml::Error> {
    check_xml(&data(name), request_id)
}

fn check_logout_xml(xml: &str) -> Result<twb_saml::InboundLogout, twb_saml::Error> {
    let fields = vec![("SAMLRequest".to_string(), STANDARD.encode(xml.as_bytes()))];
    let mut store = MemoryStore::at_fixed(now());
    check_logout_request(&settings(), MessageInput::Post(&fields), &mut store, now())
}

#[test]
fn rev24_decoy_cdata_weak_sha1_attack_is_refused() {
    let result = check("rev24_attack_decoy_cdata_sha1.xml", "_req-valid-1");
    assert!(
        result.is_err(),
        "the decoy + CDATA weak-SHA1 attack was accepted: {:?}",
        result.map(|login| login.name_id)
    );
    assert!(
        check("rev24_prefixes_attack_decoy_sha1.xml", "_req-valid-1").is_err(),
        "the attack with other namespace prefixes must also be refused"
    );
}

#[test]
fn rev24_two_encrypted_parts_are_refused() {
    assert!(
        check("rev24_two_encrypted_parts.xml", "_req-valid-1").is_err(),
        "two EncryptedAssertion elements must be refused"
    );
    assert!(
        check("rev24_two_enc_data_one_wrapper.xml", "_req-valid-1").is_err(),
        "two EncryptedData elements inside one wrapper must be refused"
    );
}

#[test]
fn rev24_decoy_in_extensions_only_is_refused() {
    assert!(
        check("rev24_decoy_in_extensions_only.xml", "_req-valid-1").is_err(),
        "an EncryptedData outside the root EncryptedAssertion must be refused"
    );
}

#[test]
fn rev24_cdata_comment_and_unclosed_tags_are_refused() {
    assert!(
        check("rev24_encrypted_comment_plaintext.xml", "_req-valid-1").is_err(),
        "decrypted content with a comment beside the Assertion must be refused"
    );
    assert!(
        check("rev24_unclosed_decrypted_assertion.xml", "_req-valid-1").is_err(),
        "unclosed tags inside the decrypted text must be refused"
    );
    assert!(
        check("rev24_unclosed_outer.xml", "_req-valid-1").is_err(),
        "unclosed tags in the outer document must be refused"
    );
}

#[test]
fn rev24_normal_signed_and_encrypted_answers_still_pass() {
    for (name, request_id) in [
        ("response_assertion_signed.xml", "_req-valid-1"),
        ("response_ecdsa.xml", "_req-ecdsa-1"),
        ("response_encrypted.xml", "_req-valid-1"),
        ("rev11_enc_ecdsa_outer_sha256_inner.xml", "_req-valid-1"),
        ("rev24_enc_rsa_outer_rsa_inner.xml", "_req-valid-1"),
        ("rev24_enc_ecdsa_outer_rsa_inner.xml", "_req-valid-1"),
        ("rev24_enc_ecdsa_outer_ecdsa_inner.xml", "_req-valid-1"),
        ("rev24_prefixes_encrypted_rsa.xml", "_req-valid-1"),
        ("rev24_prefixes_encrypted_ecdsa.xml", "_req-valid-1"),
        ("rev24_enc_inherited_namespaces_ecdsa.xml", "_req-valid-1"),
        ("rev24_enc_retrieval_key_ecdsa.xml", "_req-valid-1"),
    ] {
        let login = check(name, request_id)
            .unwrap_or_else(|error| panic!("{name} must still pass: {error:?}"));
        assert_eq!(
            login.name_id.as_deref(),
            Some("alice@example.test"),
            "{name}"
        );
    }
}

#[test]
fn rev24_unpadded_and_line_broken_base64_ecdsa_answer_is_read() {
    let xml = data("response_ecdsa.xml");
    let padded = STANDARD.encode(xml.as_bytes());
    assert!(padded.ends_with('='));
    let unpadded = padded.trim_end_matches('=');
    let fields = vec![("SAMLResponse".to_string(), unpadded.to_string())];
    let mut store = MemoryStore::at_fixed(now());
    let login = check_response(
        &settings(),
        Some(&pending("_req-ecdsa-1")),
        &fields,
        &mut store,
        now(),
    )
    .expect("unpadded base64 ECDSA response must be accepted");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));

    let mut broken = String::new();
    for (index, chunk) in unpadded.as_bytes().chunks(40).enumerate() {
        if index > 0 {
            broken.push_str("\r\n");
        }
        broken.push_str(std::str::from_utf8(chunk).expect("base64 text"));
    }
    let fields = vec![("SAMLResponse".to_string(), broken)];
    let mut store = MemoryStore::at_fixed(now());
    let login = check_response(
        &settings(),
        Some(&pending("_req-ecdsa-1")),
        &fields,
        &mut store,
        now(),
    )
    .expect("line-broken unpadded base64 ECDSA response must be accepted");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));

    let mut broken_padded = String::new();
    for (index, chunk) in padded.as_bytes().chunks(40).enumerate() {
        if index > 0 {
            broken_padded.push_str("\n");
        }
        broken_padded.push_str(std::str::from_utf8(chunk).expect("base64 text"));
    }
    let fields = vec![("SAMLResponse".to_string(), broken_padded)];
    let mut store = MemoryStore::at_fixed(now());
    let login = check_response(
        &settings(),
        Some(&pending("_req-ecdsa-1")),
        &fields,
        &mut store,
        now(),
    )
    .expect("line-broken padded base64 ECDSA response must be accepted");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));
}

#[test]
fn rev24_logout_encrypted_content_follows_the_same_closed_rule() {
    assert!(
        check_logout_xml(&data("rev24_logout_decoy_in_extensions.xml")).is_err(),
        "a logout request with a decoy EncryptedData in Extensions must be refused"
    );
    assert!(
        check_logout_xml(&data("rev24_logout_two_encrypted.xml")).is_err(),
        "a logout request with two encrypted parts must be refused"
    );
    let request = check_logout_xml(&data("rev24_logout_encrypted_id.xml"))
        .expect("a normal logout request with an EncryptedID must be accepted");
    assert_eq!(request.request_id(), "_logout-rev24-enc");
    assert_eq!(request.name_id(), Some("alice@example.test"));
}
