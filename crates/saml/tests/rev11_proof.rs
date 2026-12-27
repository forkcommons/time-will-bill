//! Review rev11 proof: the algorithm scan in `profile_for` does not see the algorithms of an
//! assertion inside an `<EncryptedAssertion>`, while the ECDSA switch opens the wider profile for
//! the decrypted assertion too.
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
        sp_slo_url: Some("https://sp.example.test/auth/saml/slo".into()),
        sp_x509_cert: Some(data("sp_cert.pem")),
        sp_private_key: Some(data("sp_key.pem")),
        idp_entity_id: IDP_ENTITY.into(),
        idp_sso_url: "https://idp.example.test/sso".into(),
        idp_slo_url: Some("https://idp.example.test/slo".into()),
        idp_x509_certs: vec![data("idp_cert.pem")],
        ..Settings::default()
    }
}

fn settings_both() -> Settings {
    Settings {
        idp_x509_certs: vec![data("idp_cert.pem"), data("idp_ecdsa_cert.pem")],
        ..settings()
    }
}

fn pending(request_id: &str) -> PendingAuthnRequest {
    let mut snapshot = PendingAuthnRequestSnapshot::new(request_id, IDP_ENTITY, "post", SP_ACS);
    snapshot.acs_is_default = true;
    PendingAuthnRequest::from_snapshot(snapshot).expect("pending snapshot")
}

fn check(name: &str) -> Result<twb_saml::LoginResult, twb_saml::Error> {
    check_for(name, "_req-valid-1")
}

fn check_for(name: &str, request_id: &str) -> Result<twb_saml::LoginResult, twb_saml::Error> {
    let xml = data(name);
    let fields = vec![("SAMLResponse".to_string(), STANDARD.encode(xml.as_bytes()))];
    let mut store = MemoryStore::at_fixed(now());
    check_response(
        &settings_both(),
        Some(&pending(request_id)),
        &fields,
        &mut store,
        now(),
    )
}

#[test]
fn sha1_signed_assertion_is_refused_even_when_encrypted_under_an_ecdsa_response() {
    // Control: plaintext SHA-1 response is refused.
    assert!(
        check("response_sha1.xml").is_err(),
        "plaintext SHA-1 refused"
    );
    // Control: strict RSA-SHA256 outer response refuses the encrypted SHA-1 inner assertion.
    assert!(
        check("rev11_enc_rsa_outer_sha1_inner.xml").is_err(),
        "encrypted SHA-1 inner assertion under a strict profile must be refused"
    );
    // Sanity: the same structure with an SHA-256 inner assertion is accepted.
    let ok = check("rev11_enc_ecdsa_outer_sha256_inner.xml").expect("sha256 inner accepted");
    assert_eq!(ok.name_id.as_deref(), Some("alice@example.test"));

    // The bug: outer ECDSA-SHA256 response switches to ExcludeWeakAlgorithms, the scan cannot
    // see the encrypted inner assertion, and saml-rs verifies it under ExcludeWeakAlgorithms,
    // which allows RSA-SHA1/SHA-1. The app says SHA-1 and every other algorithm are refused.
    let result = check("rev11_enc_ecdsa_outer_sha1_inner.xml");
    assert!(
        result.is_err(),
        "SHA-1 signed assertion inside EncryptedAssertion was ACCEPTED: {:?}",
        result.map(|l| l.name_id)
    );
}

#[test]
fn ecdsa_profile_refuses_unsigned_wrong_mixed_and_wrapped_answers() {
    // The accepted ECDSA baseline.
    let valid = check_for("response_ecdsa.xml", "_req-ecdsa-1").expect("valid ECDSA assertion");
    assert_eq!(valid.name_id.as_deref(), Some("alice@example.test"));
    // A wrong ECDSA signature.
    assert!(
        check_for("response_ecdsa_wrong.xml", "_req-ecdsa-1").is_err(),
        "wrong ECDSA signature must be refused"
    );
    // Unsigned response (no SignatureMethod: strict profile; no signed assertion).
    assert!(check("response_unsigned.xml").is_err(), "unsigned refused");
    // Algorithm mix in plaintext: ECDSA-SHA256 Response + RSA-SHA1 Assertion: the scan sees SHA-1.
    assert!(
        check("rev11_mixed_ecdsa_resp_sha1_assertion.xml").is_err(),
        "plaintext SHA-1 assertion under an ECDSA response must be refused"
    );
    // Wrapped: an unsigned clone Assertion placed before the signed one.
    assert!(
        check_for("rev11_ecdsa_xsw_duplicate_assertion.xml", "_req-ecdsa-1").is_err(),
        "a second, unsigned assertion must be refused"
    );
}

fn logout_request(name: &str) -> Result<twb_saml::InboundLogout, twb_saml::Error> {
    let xml = data(name);
    let fields = vec![("SAMLRequest".to_string(), STANDARD.encode(xml.as_bytes()))];
    let mut store = MemoryStore::at_fixed(now());
    check_logout_request(
        &settings_both(),
        MessageInput::Post(&fields),
        &mut store,
        now(),
    )
}

#[test]
fn ecdsa_logout_request_is_checked_and_unsigned_tampered_or_sha1_is_refused() {
    let request = logout_request("rev11_logout_request_ecdsa.xml").expect("ECDSA logout request");
    assert_eq!(request.request_id(), "_logout-req-r11");
    assert_eq!(request.name_id(), Some("alice@example.test"));
    assert!(
        logout_request("rev11_logout_request_ecdsa_tampered.xml").is_err(),
        "tampered ECDSA logout request must be refused"
    );
    assert!(
        logout_request("rev11_logout_request_sha1.xml").is_err(),
        "SHA-1 logout request must be refused"
    );
    assert!(
        logout_request("rev11_logout_request_unsigned.xml").is_err(),
        "unsigned logout request must be refused"
    );
}
