//! Attack and behaviour tests with replies signed by an independent signer
//! (Python signxml; see tests/data/generate.py). Fixed clock:
//! 2026-01-15T12:00:00Z.

use std::fs;
use std::io::Read;
use std::time::{Duration, SystemTime};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use flate2::read::DeflateDecoder;
use twb_saml::{
    check_logout_request, check_logout_response, check_response, respond_logout, sp_metadata,
    start_login, start_logout, Delivery, Error, InboundLogout, LoginOptions, LoginResult,
    LogoutOptions, LogoutResult, MemoryStore, MessageInput, OneUseStore, PendingAuthnRequest,
    PendingAuthnRequestSnapshot, PendingLogoutRequest, PendingLogoutRequestSnapshot,
    RequestBinding, Settings, StartedLogin,
};

const IDP_ENTITY: &str = "https://idp.example.test/metadata";
const SP_ENTITY: &str = "https://sp.example.test/auth/saml/metadata";
const SP_ACS: &str = "https://sp.example.test/auth/saml/acs";
const SP_SLO: &str = "https://sp.example.test/auth/saml/slo";
const IDP_SLO: &str = "https://idp.example.test/slo";
const NAMEID_EMAIL: &str = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress";

fn now() -> SystemTime {
    // 2026-01-15T12:00:00Z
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
        idp_slo_url: Some(IDP_SLO.into()),
        idp_x509_certs: vec![data("idp_cert.pem")],
        ..Settings::default()
    }
}

fn b64(text: &str) -> String {
    STANDARD.encode(text.as_bytes())
}

fn response_fields(name: &str) -> Vec<(String, String)> {
    vec![("SAMLResponse".to_string(), b64(&data(name)))]
}

fn pending(request_id: &str) -> PendingAuthnRequest {
    let mut snapshot = PendingAuthnRequestSnapshot::new(request_id, IDP_ENTITY, "post", SP_ACS);
    snapshot.acs_is_default = true;
    PendingAuthnRequest::from_snapshot(snapshot).expect("pending snapshot")
}

fn check(
    settings: &Settings,
    xml_name: &str,
    request_id: Option<&str>,
    store: &mut dyn OneUseStore,
) -> Result<LoginResult, Error> {
    let fields = response_fields(xml_name);
    match request_id {
        Some(id) => {
            let pending = pending(id);
            check_response(settings, Some(&pending), &fields, store, now())
        }
        None => check_response(settings, None, &fields, store, now()),
    }
}

fn assert_refused(result: Result<LoginResult, Error>, case: &str) {
    match result {
        Ok(login) => panic!("{case} was accepted as {:?}", login.name_id),
        Err(error) => {
            // Print nothing on success; the error proves the refusal.
            let _ = error.to_string();
        }
    }
}

fn ecdsa_settings() -> Settings {
    Settings {
        idp_x509_certs: vec![data("idp_ecdsa_cert.pem")],
        ..settings()
    }
}

// --- Normal login ---

#[test]
fn ecdsa_signed_assertion_is_accepted() {
    let settings = ecdsa_settings();
    let mut store = MemoryStore::at_fixed(now());
    let login = check(
        &settings,
        "response_ecdsa.xml",
        Some("_req-ecdsa-1"),
        &mut store,
    )
    .expect("an ECDSA-SHA256 signed assertion, as the old program took");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));
    assert_eq!(login.issuer, IDP_ENTITY);
    assert_eq!(login.assertion_id, "_assert-ecdsa-1");
    assert_eq!(login.response_id, "_resp-ecdsa-1");
}

#[test]
fn wrong_ecdsa_signature_is_refused() {
    let settings = ecdsa_settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_ecdsa_wrong.xml",
        Some("_req-ecdsa-1"),
        &mut store,
    );
    assert_refused(result, "an ECDSA signature that does not match");
}

#[test]
fn valid_assertion_signed_response_is_accepted() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let login = check(
        &settings,
        "response_assertion_signed.xml",
        Some("_req-valid-1"),
        &mut store,
    )
    .expect("valid response");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));
    assert_eq!(login.name_id_format.as_deref(), Some(NAMEID_EMAIL));
    assert_eq!(login.issuer, IDP_ENTITY);
    assert_eq!(login.assertion_id, "_assert-valid-1");
    assert_eq!(login.response_id, "_resp-valid-1");
    assert_eq!(login.in_response_to.as_deref(), Some("_req-valid-1"));
    assert_eq!(login.audiences, vec![SP_ENTITY.to_string()]);
    assert_eq!(login.session_indexes, vec!["_sess-valid-1".to_string()]);
    assert_eq!(
        login.attributes.get("mail"),
        Some(&vec!["alice@example.test".to_string()])
    );
    assert_eq!(
        login.attributes.get("memberOf"),
        Some(&vec!["staff".to_string(), "admins".to_string()])
    );
    assert!(login.session_not_on_or_after.is_some());

    let claims = login.claims();
    assert_eq!(claims.subject, "alice@example.test");
    assert_eq!(claims.issuer, IDP_ENTITY);
    assert_eq!(claims.email.as_deref(), Some("alice@example.test"));
    assert_eq!(claims.given_name, "Alice");
    assert_eq!(claims.family_name, "Example");
    assert_eq!(claims.full_name.as_deref(), Some("Alice Example"));
    assert_eq!(
        claims.groups,
        vec!["staff".to_string(), "admins".to_string()]
    );
}

#[test]
fn response_signed_only_is_accepted_when_assertions_need_not_be_signed() {
    let mut settings = settings();
    settings.want_assertions_signed = false;
    let mut store = MemoryStore::at_fixed(now());
    let login = check(
        &settings,
        "response_response_signed.xml",
        Some("_req-valid-2"),
        &mut store,
    )
    .expect("response-signed response");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));
    assert_eq!(login.issuer, IDP_ENTITY);
}

#[test]
fn response_signed_only_is_refused_when_assertions_must_be_signed() {
    let settings = settings();
    assert!(settings.want_assertions_signed);
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_response_signed.xml",
        Some("_req-valid-2"),
        &mut store,
    );
    assert!(matches!(
        result,
        Err(Error::Saml(saml_rs::SamlError::AssertionSignatureRequired))
    ));
}

#[test]
fn idp_initiated_response_is_accepted_when_allowed() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let login = check(&settings, "response_unsolicited.xml", None, &mut store)
        .expect("unsolicited response");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));
    assert_eq!(login.in_response_to, None);
}

#[test]
fn idp_initiated_response_is_refused_when_not_allowed() {
    let mut settings = settings();
    settings.allow_idp_initiated = false;
    let mut store = MemoryStore::at_fixed(now());
    let result = check(&settings, "response_unsolicited.xml", None, &mut store);
    assert!(matches!(result, Err(Error::IdpInitiatedNotAllowed)));
}

#[test]
fn sp_initiated_response_without_its_pending_request_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(&settings, "response_assertion_signed.xml", None, &mut store);
    assert!(result.is_err());
}

#[test]
fn wrong_in_response_to_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_assertion_signed.xml",
        Some("_req-other"),
        &mut store,
    );
    assert!(result.is_err());
}

// --- Certificates ---

#[test]
fn response_signed_by_another_certificate_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_other_cert.xml",
        Some("_req-valid-1"),
        &mut store,
    );
    assert!(result.is_err());
}

#[test]
fn response_signed_by_a_second_trusted_certificate_is_accepted() {
    let mut settings = settings();
    settings.idp_x509_certs = vec![data("idp_cert.pem"), data("idp2_cert.pem")];
    let mut store = MemoryStore::at_fixed(now());
    let login = check(
        &settings,
        "response_other_cert.xml",
        Some("_req-valid-1"),
        &mut store,
    )
    .expect("second trusted certificate");
    assert_eq!(login.issuer, IDP_ENTITY);
}

// --- Attack tests ---

#[test]
fn unsigned_response_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    assert_refused(
        check(
            &settings,
            "response_unsigned.xml",
            Some("_req-valid-1"),
            &mut store,
        ),
        "unsigned response",
    );
}

#[test]
fn changed_attribute_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    assert_refused(
        check(
            &settings,
            "response_changed_attribute.xml",
            Some("_req-valid-1"),
            &mut store,
        ),
        "changed attribute",
    );
}

#[test]
fn old_response_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_expired.xml",
        Some("_req-expired-1"),
        &mut store,
    );
    let refused_for_time = matches!(
        &result,
        Err(Error::Saml(saml_rs::SamlError::TimeWindowInvalid { .. }))
            | Err(Error::Saml(
                saml_rs::SamlError::SubjectConfirmationInvalid {
                    reason: saml_rs::SubjectConfirmationReason::TimeWindowInvalid,
                    ..
                }
            ))
    );
    if !refused_for_time {
        panic!("expected a time window refusal, got {result:?}");
    }
}

#[test]
fn reply_used_twice_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let pending = pending("_req-valid-1");
    let fields = response_fields("response_assertion_signed.xml");
    check_response(&settings, Some(&pending), &fields, &mut store, now()).expect("first use");
    let second = check_response(&settings, Some(&pending), &fields, &mut store, now());
    match second {
        Err(error) if error.is_replay() => {}
        Err(other) => panic!("expected replay, got {other:?}"),
        Ok(_) => panic!("a second use of the reply was accepted"),
    }
}

#[test]
fn small_clock_skew_is_tolerated_and_zero_skew_refuses() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    // NotBefore is 30 seconds after now; the default 120 seconds accepts it.
    check(
        &settings,
        "response_future_not_before.xml",
        Some("_req-future-1"),
        &mut store,
    )
    .expect("response inside clock skew");

    let mut strict = settings;
    strict.clock_skew_seconds = 0;
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &strict,
        "response_future_not_before.xml",
        Some("_req-future-1"),
        &mut store,
    );
    assert!(result.is_err());
}

#[test]
fn pending_request_id_can_only_be_used_once() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let pending = pending("_req-valid-1");
    let first = response_fields("response_assertion_signed.xml");
    check_response(&settings, Some(&pending), &first, &mut store, now()).expect("first reply");
    // A different, correctly signed reply with the same InResponseTo must not
    // reuse the pending request.
    let second = response_fields("response_assertion_signed_second.xml");
    let result = check_response(&settings, Some(&pending), &second, &mut store, now());
    match result {
        Err(error) if error.is_replay() => {}
        Err(other) => panic!("expected replay, got {other:?}"),
        Ok(_) => panic!("a second reply for the same pending request was accepted"),
    }
}

#[test]
fn signed_response_without_audience_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_no_audience.xml",
        Some("_req-noaud-1"),
        &mut store,
    );
    match result {
        Err(Error::Saml(saml_rs::SamlError::AudienceMismatch { .. })) => {}
        other => panic!("expected an audience refusal, got {other:?}"),
    }
}

#[test]
fn empty_mail_attribute_falls_back_to_name_id() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let login = check(
        &settings,
        "response_empty_mail.xml",
        Some("_req-empty-1"),
        &mut store,
    )
    .expect("empty mail response");
    assert_eq!(login.claims().email.as_deref(), Some("alice@example.test"));
}

#[test]
fn name_id_qualifiers_are_kept_for_logout() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let login = check(
        &settings,
        "response_nameid_qualifiers.xml",
        Some("_req-qual-1"),
        &mut store,
    )
    .expect("qualified NameID response");
    assert_eq!(
        login.name_id_name_qualifier.as_deref(),
        Some("https://idp.example.test/ns")
    );
    assert_eq!(login.name_id_sp_name_qualifier.as_deref(), Some(SP_ENTITY));
    assert_eq!(login.name_id_sp_provided_id.as_deref(), Some("local-alice"));

    let options = LogoutOptions {
        name_id: login.name_id.clone().unwrap_or_default(),
        name_id_format: login.name_id_format.clone(),
        name_id_name_qualifier: login.name_id_name_qualifier.clone(),
        name_id_sp_name_qualifier: login.name_id_sp_name_qualifier.clone(),
        name_id_sp_provided_id: login.name_id_sp_provided_id.clone(),
        session_indexes: login.session_indexes.clone(),
        binding: RequestBinding::Redirect,
        relay_state: None,
    };
    let started = start_logout(&settings, &options, now()).expect("qualified logout");
    let Delivery::Redirect { url } = started.delivery else {
        panic!("expected redirect");
    };
    let xml = decode_redirect_saml(&url, "SAMLRequest");
    assert!(xml.contains("NameQualifier=\"https://idp.example.test/ns\""));
    assert!(xml.contains(&format!("SPNameQualifier=\"{SP_ENTITY}\"")));
    assert!(xml.contains("SPProvidedID=\"local-alice\""));

    let mut store = MemoryStore::at_fixed(now());
    let query = data("logout_request_qualifiers_redirect.txt");
    let request = check_logout_request(
        &settings,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    )
    .expect("qualified logout request");
    assert_eq!(
        request.name_id_name_qualifier(),
        Some("https://idp.example.test/ns")
    );
    assert_eq!(request.name_id_sp_name_qualifier(), Some(SP_ENTITY));
    assert_eq!(request.name_id_sp_provided_id(), Some("local-alice"));
    assert!(request.targets_session_with_name_id(
        "alice@example.test",
        Some(NAMEID_EMAIL),
        Some("https://idp.example.test/ns"),
        Some(SP_ENTITY),
        Some("local-alice"),
        &["_sess-valid-1".to_string()]
    ));
    assert!(!request.targets_session(
        "alice@example.test",
        Some(NAMEID_EMAIL),
        &["_sess-valid-1".to_string()]
    ));
    assert!(!request.targets_session_with_name_id(
        "alice@example.test",
        Some(NAMEID_EMAIL),
        Some("https://idp.example.test/ns"),
        Some(SP_ENTITY),
        Some("other-id"),
        &["_sess-valid-1".to_string()]
    ));
}

#[test]
fn wrong_audience_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_wrong_audience.xml",
        Some("_req-valid-1"),
        &mut store,
    );
    assert!(matches!(
        result,
        Err(Error::Saml(saml_rs::SamlError::AudienceMismatch { .. }))
    ));
}

#[test]
fn wrong_recipient_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_wrong_recipient.xml",
        Some("_req-valid-1"),
        &mut store,
    );
    assert!(result.is_err());
}

#[test]
fn wrong_issuer_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_wrong_issuer.xml",
        Some("_req-valid-1"),
        &mut store,
    );
    assert!(result.is_err());
}

#[test]
fn sha1_signature_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_sha1.xml",
        Some("_req-valid-1"),
        &mut store,
    );
    assert!(matches!(
        result,
        Err(Error::Saml(saml_rs::SamlError::AlgorithmUnsupported))
    ));
}

#[test]
fn comment_inside_name_id_keeps_the_signed_name_id() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    // The comment was added after signing inside the NameID text. Exclusive
    // C14N without comments ignores it, so the reply stays valid; reading the
    // NameID must take the whole signed text, not stop at the comment.
    match check(
        &settings,
        "response_comment_nameid.xml",
        Some("_req-valid-1"),
        &mut store,
    ) {
        Ok(login) => assert_eq!(login.name_id.as_deref(), Some("alice@example.test")),
        Err(_) => { /* refusing the reply is also safe */ }
    }
}

#[test]
fn entity_bomb_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_entity_bomb.xml",
        Some("_req-valid-1"),
        &mut store,
    );
    match result {
        Err(Error::Saml(saml_rs::SamlError::Xml { message, .. })) => {
            assert!(
                message.contains("DOCTYPE"),
                "unexpected XML error: {message}"
            );
        }
        other => panic!("expected DOCTYPE refusal, got {other:?}"),
    }
}

#[test]
fn outside_entity_is_refused() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let result = check(
        &settings,
        "response_external_entity.xml",
        Some("_req-valid-1"),
        &mut store,
    );
    match result {
        Err(Error::Saml(saml_rs::SamlError::Xml { message, .. })) => {
            assert!(
                message.contains("DOCTYPE"),
                "unexpected XML error: {message}"
            );
        }
        other => panic!("expected DOCTYPE refusal, got {other:?}"),
    }
}

// --- The 8 signature-wrapping (XSW) forms ---

fn assert_xsw_refused(name: &str, request_id: &str, want_assertions_signed: bool) {
    let mut settings = settings();
    settings.want_assertions_signed = want_assertions_signed;
    let mut store = MemoryStore::at_fixed(now());
    let result = check(&settings, name, Some(request_id), &mut store);
    match result {
        Ok(login) => panic!("{name} was accepted as {:?}", login.name_id),
        Err(error) => {
            // The refusal must come from signature/wrapping checks, not from a
            // mismatched InResponseTo or bearer confirmation.
            let wrong_reason = matches!(
                error,
                Error::Saml(saml_rs::SamlError::InResponseToMismatch { .. })
                    | Error::Saml(saml_rs::SamlError::SubjectConfirmationInvalid { .. })
            );
            assert!(
                !wrong_reason,
                "{name} was refused for correlation: {error:?}"
            );
        }
    }
}

#[test]
fn xsw1_evil_response_with_signed_clone_inside_signature_is_refused() {
    assert_xsw_refused("xsw1.xml", "_req-valid-2", false);
}

#[test]
fn xsw2_evil_response_with_signed_clone_before_signature_is_refused() {
    assert_xsw_refused("xsw2.xml", "_req-valid-2", false);
}

#[test]
fn xsw3_evil_assertion_before_signed_assertion_is_refused() {
    assert_xsw_refused("xsw3.xml", "_req-valid-1", true);
}

#[test]
fn xsw4_signed_assertion_inside_evil_assertion_is_refused() {
    assert_xsw_refused("xsw4.xml", "_req-valid-1", true);
}

#[test]
fn xsw5_evil_assertion_with_unsigned_clone_at_end_is_refused() {
    assert_xsw_refused("xsw5.xml", "_req-valid-1", true);
}

#[test]
fn xsw6_evil_assertion_with_unsigned_clone_in_signature_is_refused() {
    assert_xsw_refused("xsw6.xml", "_req-valid-1", true);
}

#[test]
fn xsw7_evil_assertion_in_extensions_is_refused() {
    assert_xsw_refused("xsw7.xml", "_req-valid-1", true);
}

#[test]
fn xsw8_evil_assertion_with_clone_in_object_is_refused() {
    assert_xsw_refused("xsw8.xml", "_req-valid-1", true);
}

// --- Encrypted assertion ---

#[test]
fn encrypted_assertion_is_accepted() {
    let settings = settings();
    let mut store = MemoryStore::at_fixed(now());
    let login = check(
        &settings,
        "response_encrypted.xml",
        Some("_req-valid-1"),
        &mut store,
    )
    .expect("encrypted assertion");
    assert_eq!(login.name_id.as_deref(), Some("alice@example.test"));
    assert_eq!(login.issuer, IDP_ENTITY);
    assert_eq!(
        login.attributes.get("mail"),
        Some(&vec!["alice@example.test".to_string()])
    );
}

#[test]
fn encrypted_assertion_without_sp_private_key_is_refused() {
    let mut settings = settings();
    settings.sp_x509_cert = None;
    settings.sp_private_key = None;
    let mut store = MemoryStore::at_fixed(now());
    assert_refused(
        check(
            &settings,
            "response_encrypted.xml",
            Some("_req-valid-1"),
            &mut store,
        ),
        "encrypted assertion without SP key",
    );
}

// --- SP metadata and AuthnRequest ---

#[test]
fn sp_metadata_has_the_expected_values() {
    let mut settings = settings();
    let metadata = sp_metadata(&settings, now()).expect("metadata");
    assert!(metadata.contains(&format!("entityID=\"{SP_ENTITY}\"")));
    assert!(metadata.contains(SP_ACS));
    assert!(metadata.contains("urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST"));
    assert!(metadata.contains(NAMEID_EMAIL));
    assert!(metadata.contains("WantAssertionsSigned=\"true\""));
    assert!(metadata.contains(SP_SLO));

    settings.want_assertions_signed = false;
    let metadata = sp_metadata(&settings, now()).expect("metadata");
    assert!(metadata.contains("WantAssertionsSigned=\"false\""));
}

#[test]
fn sp_metadata_publishes_signed_authn_requests_when_set() {
    let mut settings = settings();
    settings.sign_authn_requests = true;
    let metadata = sp_metadata(&settings, now()).expect("metadata");
    assert!(metadata.contains("AuthnRequestsSigned=\"true\""));
}

#[test]
fn sp_metadata_works_without_idp_settings() {
    let settings = Settings {
        base_url: "https://sp.example.test".into(),
        ..Settings::default()
    };
    let metadata = sp_metadata(&settings, now()).expect("metadata");
    assert!(metadata.contains(&format!("entityID=\"{SP_ENTITY}\"")));
    assert!(metadata.contains(SP_ACS));
}

fn redirect_query(url: &str) -> &str {
    url.split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_else(|| panic!("no query in {url}"))
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let high = (bytes[index + 1] as char).to_digit(16);
                let low = (bytes[index + 2] as char).to_digit(16);
                match (high, low) {
                    (Some(high), Some(low)) => {
                        out.push((high * 16 + low) as u8);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).expect("UTF-8 query value")
}

fn query_param(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        (key == name).then(|| percent_decode(value))
    })
}

fn decode_redirect_saml(url: &str, param: &str) -> String {
    let query = redirect_query(url);
    let encoded = query_param(query, param).expect("SAML parameter");
    let compressed = STANDARD.decode(encoded).expect("base64 parameter");
    let mut decoder = DeflateDecoder::new(&compressed[..]);
    let mut xml = String::new();
    decoder.read_to_string(&mut xml).expect("deflate XML");
    xml
}

fn decode_post_saml(fields: &[(String, String)], param: &str) -> String {
    let value = fields
        .iter()
        .find(|(name, _)| name == param)
        .map(|(_, value)| value)
        .expect("SAML form field");
    let bytes = STANDARD.decode(value).expect("base64 form field");
    String::from_utf8(bytes).expect("UTF-8 XML")
}

fn started_login(
    settings: &Settings,
    binding: RequestBinding,
    sign: bool,
    relay_state: Option<&str>,
) -> StartedLogin {
    start_login(
        settings,
        &LoginOptions {
            binding,
            sign,
            relay_state: relay_state.map(str::to_string),
        },
        now(),
    )
    .expect("start login")
}

#[test]
fn unsigned_redirect_authn_request_is_built_without_signature() {
    let settings = settings();
    let started = started_login(
        &settings,
        RequestBinding::Redirect,
        false,
        Some("next=/home"),
    );
    let Delivery::Redirect { url } = &started.delivery else {
        panic!("expected redirect");
    };
    assert!(url.starts_with("https://idp.example.test/sso?"));
    let query = redirect_query(url);
    assert!(query_param(query, "SAMLRequest").is_some());
    assert_eq!(
        query_param(query, "RelayState").as_deref(),
        Some("next=/home")
    );
    assert!(query_param(query, "SigAlg").is_none());
    assert!(query_param(query, "Signature").is_none());
    let xml = decode_redirect_saml(url, "SAMLRequest");
    assert!(xml.contains("AuthnRequest"));
    assert!(xml.contains(&format!("ID=\"{}\"", started.pending.request_id().as_str())));
    assert!(xml.contains(&format!("Issuer>{SP_ENTITY}</")));
    assert!(xml.contains("Destination=\"https://idp.example.test/sso\""));
    assert!(xml.contains(&format!("AssertionConsumerServiceURL=\"{SP_ACS}\"")));
    assert!(xml.contains(NAMEID_EMAIL));
    assert!(!xml.contains("Signature"));
}

#[test]
fn signed_redirect_authn_request_carries_query_signature() {
    let settings = settings();
    let started = started_login(&settings, RequestBinding::Redirect, true, None);
    let Delivery::Redirect { url } = &started.delivery else {
        panic!("expected redirect");
    };
    let query = redirect_query(url);
    assert!(query_param(query, "SAMLRequest").is_some());
    let sig_alg = query_param(query, "SigAlg").expect("SigAlg");
    assert_eq!(sig_alg, "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256");
    assert!(query_param(query, "Signature").is_some());
}

#[test]
fn unsigned_post_authn_request_has_no_signature() {
    let settings = settings();
    let started = started_login(&settings, RequestBinding::Post, false, Some("state-1"));
    let Delivery::Post { action, fields } = &started.delivery else {
        panic!("expected post");
    };
    assert_eq!(action, "https://idp.example.test/sso");
    let xml = decode_post_saml(fields, "SAMLRequest");
    assert!(xml.contains("AuthnRequest"));
    assert!(!xml.contains("Signature"));
    assert!(fields
        .iter()
        .any(|(name, value)| name == "RelayState" && value == "state-1"));
    assert!(!fields.iter().any(|(name, _)| name == "SigAlg"));
}

#[test]
fn signed_post_authn_request_embeds_xml_signature() {
    let settings = settings();
    let started = started_login(&settings, RequestBinding::Post, true, None);
    let Delivery::Post { action, fields } = &started.delivery else {
        panic!("expected post");
    };
    assert_eq!(action, "https://idp.example.test/sso");
    let xml = decode_post_saml(fields, "SAMLRequest");
    assert!(xml.contains("Signature"));
    assert!(xml.contains("SignatureValue"));
    assert!(!fields.iter().any(|(name, _)| name == "SigAlg"));
}

#[test]
fn start_login_works_without_idp_certificate() {
    let mut settings = settings();
    settings.idp_x509_certs.clear();
    let started = started_login(&settings, RequestBinding::Redirect, false, None);
    assert!(matches!(started.delivery, Delivery::Redirect { .. }));
}

#[test]
fn signed_authn_request_without_sp_key_is_refused() {
    let mut settings = settings();
    settings.sp_x509_cert = None;
    settings.sp_private_key = None;
    let result = start_login(
        &settings,
        &LoginOptions {
            binding: RequestBinding::Redirect,
            sign: true,
            relay_state: None,
        },
        now(),
    );
    assert!(matches!(
        result,
        Err(Error::Saml(_)) | Err(Error::Settings(_))
    ));
}

#[test]
fn pending_login_snapshot_round_trips() {
    let settings = settings();
    let started = started_login(&settings, RequestBinding::Redirect, false, Some("abc"));
    let snapshot = started.snapshot();
    let restored = PendingAuthnRequest::from_snapshot(snapshot).expect("restore pending");
    assert_eq!(
        restored.request_id().as_str(),
        started.pending.request_id().as_str()
    );
    assert_eq!(
        restored.relay_state().map(|value| value.as_str()),
        Some("abc")
    );
}

// --- Single logout ---

fn logout_settings() -> Settings {
    settings()
}

#[test]
fn idp_logout_request_over_redirect_is_checked_and_answered() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let query = data("logout_request_redirect.txt");
    let request = check_logout_request(
        &settings,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    )
    .expect("logout request");
    assert_eq!(request.issuer(), IDP_ENTITY);
    assert_eq!(request.request_id(), "_logout-req-idp-1");
    assert_eq!(request.name_id(), Some("alice@example.test"));
    assert_eq!(request.name_id_format(), Some(NAMEID_EMAIL));
    assert_eq!(request.session_indexes(), &["_sess-valid-1".to_string()]);
    assert_eq!(request.relay_state(), Some("logout-state-1"));
    assert!(request.targets_session(
        "alice@example.test",
        Some(NAMEID_EMAIL),
        &["_sess-valid-1".to_string()]
    ));
    assert!(!request.targets_session(
        "bob@example.test",
        Some(NAMEID_EMAIL),
        &["_sess-valid-1".to_string()]
    ));
    assert!(!request.targets_session(
        "alice@example.test",
        Some(NAMEID_EMAIL),
        &["_sess-other".to_string()]
    ));

    let delivery = respond_logout(&settings, &request, true, RequestBinding::Redirect, now())
        .expect("logout response");
    let Delivery::Redirect { url } = delivery else {
        panic!("expected redirect");
    };
    assert!(url.starts_with(&format!("{IDP_SLO}?")));
    let response_query = redirect_query(&url);
    assert_eq!(
        query_param(response_query, "RelayState").as_deref(),
        Some("logout-state-1")
    );
    assert!(query_param(response_query, "SAMLResponse").is_some());
    assert!(query_param(response_query, "Signature").is_some());
}

#[test]
fn a_logout_request_used_twice_is_refused() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let query = data("logout_request_redirect.txt");
    check_logout_request(
        &settings,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    )
    .expect("first logout request");
    let second = check_logout_request(
        &settings,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    );
    match second {
        Err(error) if error.is_replay() => {}
        Err(other) => panic!("expected replay, got {other:?}"),
        Ok(_) => panic!("a second use of the logout request was accepted"),
    }
}

#[test]
fn unsigned_logout_request_is_refused() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let query = data("logout_request_unsigned_redirect.txt");
    let result = check_logout_request(
        &settings,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    );
    assert!(result.is_err());
}

#[test]
fn idp_logout_request_over_post_is_checked_and_answered() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let fields = vec![(
        "SAMLRequest".to_string(),
        b64(&data("logout_request_post.xml")),
    )];
    let request: InboundLogout =
        check_logout_request(&settings, MessageInput::Post(&fields), &mut store, now())
            .expect("logout request over post");
    assert_eq!(request.request_id(), "_logout-req-idp-2");
    assert_eq!(request.name_id(), Some("alice@example.test"));
    let delivery = respond_logout(&settings, &request, true, RequestBinding::Post, now())
        .expect("logout response over post");
    let Delivery::Post { action, fields } = delivery else {
        panic!("expected post");
    };
    assert_eq!(action, IDP_SLO);
    let xml = decode_post_saml(&fields, "SAMLResponse");
    assert!(xml.contains("LogoutResponse"));
    assert!(xml.contains("Success"));
}

#[test]
fn sp_initiated_logout_builds_signed_redirect_and_post() {
    let settings = logout_settings();
    let options = |binding| LogoutOptions {
        name_id: "alice@example.test".into(),
        name_id_format: Some(NAMEID_EMAIL.into()),
        name_id_name_qualifier: None,
        name_id_sp_name_qualifier: None,
        name_id_sp_provided_id: None,
        session_indexes: vec!["_sess-valid-1".into()],
        binding,
        relay_state: Some("sp-logout-state".into()),
    };

    let redirect = start_logout(&settings, &options(RequestBinding::Redirect), now())
        .expect("logout redirect");
    let Delivery::Redirect { url } = redirect.delivery else {
        panic!("expected redirect");
    };
    assert!(url.starts_with(&format!("{IDP_SLO}?")));
    let query = redirect_query(&url);
    assert_eq!(
        query_param(query, "RelayState").as_deref(),
        Some("sp-logout-state")
    );
    assert!(query_param(query, "Signature").is_some());
    let xml = decode_redirect_saml(&url, "SAMLRequest");
    assert!(xml.contains("LogoutRequest"));
    assert!(xml.contains("alice@example.test"));
    assert!(xml.contains(NAMEID_EMAIL));
    assert!(xml.contains(">_sess-valid-1<"));
    assert!(xml.contains(&format!("Destination=\"{IDP_SLO}\"")));
    assert!(xml.contains(SP_ENTITY));

    let post = start_logout(&settings, &options(RequestBinding::Post), now()).expect("logout post");
    let Delivery::Post { action, fields } = post.delivery else {
        panic!("expected post");
    };
    assert_eq!(action, IDP_SLO);
    let xml = decode_post_saml(&fields, "SAMLRequest");
    assert!(xml.contains("LogoutRequest"));
    assert!(xml.contains("Signature"));
    assert!(fields
        .iter()
        .any(|(name, value)| name == "RelayState" && value == "sp-logout-state"));
}

#[test]
fn sp_initiated_logout_response_over_redirect_is_accepted() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let mut snapshot = PendingLogoutRequestSnapshot::new("_logout-req-1", IDP_ENTITY, "redirect");
    snapshot.relay_state = Some("sp-logout-state".into());
    let pending = PendingLogoutRequest::from_snapshot(snapshot).expect("pending logout");
    let query = data("logout_response_redirect.txt");
    let result: LogoutResult = check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    )
    .expect("logout response");
    assert_eq!(result.issuer, IDP_ENTITY);
    assert_eq!(result.relay_state.as_deref(), Some("sp-logout-state"));
    assert!(result.status_uri.ends_with(":status:Success"));
}

#[test]
fn sp_initiated_logout_response_over_post_is_accepted() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let snapshot = PendingLogoutRequestSnapshot::new("_logout-req-2", IDP_ENTITY, "post");
    let pending = PendingLogoutRequest::from_snapshot(snapshot).expect("pending logout");
    let fields = vec![(
        "SAMLResponse".to_string(),
        b64(&data("logout_response_post.xml")),
    )];
    let result = check_logout_response(
        &settings,
        &pending,
        MessageInput::Post(&fields),
        &mut store,
        now(),
    )
    .expect("logout response over post");
    assert_eq!(result.issuer, IDP_ENTITY);
}

#[test]
fn a_logout_response_used_twice_is_refused() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let mut snapshot = PendingLogoutRequestSnapshot::new("_logout-req-1", IDP_ENTITY, "redirect");
    snapshot.relay_state = Some("sp-logout-state".into());
    let pending = PendingLogoutRequest::from_snapshot(snapshot).expect("pending logout");
    let query = data("logout_response_redirect.txt");
    check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    )
    .expect("first logout response");
    let second = check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    );
    match second {
        Err(error) if error.is_replay() => {}
        Err(other) => panic!("expected replay, got {other:?}"),
        Ok(_) => panic!("a second use of the logout response was accepted"),
    }
}

#[test]
fn logout_response_for_another_request_is_refused() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let mut snapshot = PendingLogoutRequestSnapshot::new("_logout-other", IDP_ENTITY, "redirect");
    snapshot.relay_state = Some("sp-logout-state".into());
    let pending = PendingLogoutRequest::from_snapshot(snapshot).expect("pending logout");
    let query = data("logout_response_redirect.txt");
    let result = check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    );
    assert!(result.is_err());
}

#[test]
fn pending_logout_request_id_can_only_be_used_once() {
    let settings = logout_settings();
    let mut store = MemoryStore::at_fixed(now());
    let mut snapshot = PendingLogoutRequestSnapshot::new("_logout-req-1", IDP_ENTITY, "redirect");
    snapshot.relay_state = Some("sp-logout-state".into());
    let pending = PendingLogoutRequest::from_snapshot(snapshot).expect("pending logout");
    let first = data("logout_response_redirect.txt");
    check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(first.trim()),
        &mut store,
        now(),
    )
    .expect("first logout response");
    // A second, correctly signed response with the same InResponseTo and a
    // new response ID must not reuse the pending LogoutRequest.
    let second = data("logout_response_redirect_second.txt");
    let result = check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(second.trim()),
        &mut store,
        now(),
    );
    match result {
        Err(error) if error.is_replay() => {}
        Err(other) => panic!("expected replay, got {other:?}"),
        Ok(_) => panic!("a second logout response for the same pending request was accepted"),
    }
}

#[test]
fn logout_without_slo_urls_is_refused() {
    let mut settings = logout_settings();
    settings.sp_slo_url = None;
    let options = LogoutOptions {
        name_id: "alice@example.test".into(),
        name_id_format: Some(NAMEID_EMAIL.into()),
        name_id_name_qualifier: None,
        name_id_sp_name_qualifier: None,
        name_id_sp_provided_id: None,
        session_indexes: vec!["_sess-valid-1".into()],
        binding: RequestBinding::Redirect,
        relay_state: None,
    };
    let result = start_logout(&settings, &options, now());
    assert!(matches!(result, Err(Error::Settings(_))));
}
