//! F1: a deeply nested EncryptedAssertion must not overflow the stack in the
//! pre-scan serialization.

use std::fs;
use std::time::{Duration, Instant, SystemTime};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use twb_saml::{check_response, Error, MemoryStore, Settings};

const IDP_ENTITY: &str = "https://idp.example.test/metadata";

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
        sp_x509_cert: Some(data("sp_cert.pem")),
        sp_private_key: Some(data("sp_key.pem")),
        idp_entity_id: IDP_ENTITY.into(),
        idp_sso_url: "https://idp.example.test/sso".into(),
        idp_x509_certs: vec![data("idp_cert.pem")],
        ..Settings::default()
    }
}

#[test]
fn rev16_deep_encrypted_wrapper_serialization_is_refused() {
    let depth = 20_000usize;
    let mut xml = String::from(
        "<samlp:Response xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
         xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\" \
         xmlns:xenc=\"http://www.w3.org/2001/04/xmlenc#\" \
         ID=\"_resp-deep\" Version=\"2.0\" IssueInstant=\"2026-01-15T11:59:30Z\">\
         <saml:EncryptedAssertion>\
         <xenc:EncryptedData Type=\"http://www.w3.org/2001/04/xmlenc#Element\">",
    );
    for _ in 0..depth {
        xml.push_str("<a>");
    }
    for _ in 0..depth {
        xml.push_str("</a>");
    }
    xml.push_str("</xenc:EncryptedData></saml:EncryptedAssertion></samlp:Response>");
    println!(
        "F1 xml bytes={} base64 bytes={} depth={depth}",
        xml.len(),
        STANDARD.encode(xml.as_bytes()).len()
    );
    let fields = vec![("SAMLResponse".to_string(), STANDARD.encode(xml.as_bytes()))];
    let started = Instant::now();
    let result = check_response(
        &settings(),
        None,
        &fields,
        &mut MemoryStore::at_fixed(now()),
        now(),
    );
    let elapsed = started.elapsed();
    println!("F1 elapsed={elapsed:?} outcome={result:?}");
    match result {
        Err(Error::Limit { .. }) => {}
        other => panic!("deep nesting must be refused by a depth limit, got {other:?}"),
    }
    assert!(
        elapsed < Duration::from_millis(500),
        "deep nesting took {elapsed:?}"
    );
}
