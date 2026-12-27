//! Review rev16 proofs for the unauthenticated denial-of-service in the SAML
//! pre-scan (F1-F4) and logout-response replay after retention (F6).
//! Time and memory are measured and printed with `--nocapture`.

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use twb_saml::{
    check_logout_response, check_response, Error, MemoryStore, MessageInput, PendingLogoutRequest,
    PendingLogoutRequestSnapshot, Settings,
};

const IDP_ENTITY: &str = "https://idp.example.test/metadata";

fn now() -> SystemTime {
    // 2026-01-15T12:00:00Z
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_478_400)
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_478_400 + seconds)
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

fn fields_for(xml: &str) -> Vec<(String, String)> {
    vec![("SAMLResponse".to_string(), STANDARD.encode(xml.as_bytes()))]
}

fn check_xml(xml: &str) -> Result<twb_saml::LoginResult, Error> {
    let fields = fields_for(xml);
    let mut store = MemoryStore::at_fixed(now());
    check_response(&settings(), None, &fields, &mut store, now())
}

fn response_with_body(body: &str) -> String {
    format!(
        "<samlp:Response xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
         xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\" \
         xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\" \
         xmlns:xenc=\"http://www.w3.org/2001/04/xmlenc#\" \
         ID=\"_resp-rev16\" Version=\"2.0\" IssueInstant=\"2026-01-15T11:59:30Z\">\
         <saml:Issuer>{IDP_ENTITY}</saml:Issuer>{body}</samlp:Response>"
    )
}

fn encrypted_key_xml(bytes: &[u8]) -> String {
    let cipher = STANDARD.encode(bytes);
    format!(
        "<xenc:EncryptedKey>\
         <xenc:EncryptionMethod Algorithm=\"http://www.w3.org/2001/04/xmlenc#rsa-oaep-mgf1p\"/>\
         <xenc:CipherData><xenc:CipherValue>{cipher}</xenc:CipherValue></xenc:CipherData>\
         </xenc:EncryptedKey>"
    )
}

// --- F2: many EncryptedKey elements try every RSA key ------------------------

#[test]
fn rev16_dos_encrypted_key_list_is_refused_before_decryption() {
    let limit = 1500usize;
    let mut body = String::new();
    for index in 0..limit {
        let mut bytes = [0u8; 256];
        let mut value = (index as u32).wrapping_mul(2654435761).wrapping_add(1);
        for byte in &mut bytes {
            value = value.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = (value >> 16) as u8;
        }
        body.push_str(&encrypted_key_xml(&bytes));
    }
    let xml = response_with_body(&format!(
        "<saml:EncryptedAssertion>\
         <xenc:EncryptedData Type=\"http://www.w3.org/2001/04/xmlenc#Element\">\
         <xenc:EncryptionMethod Algorithm=\"http://www.w3.org/2001/04/xmlenc#aes256-cbc\"/>\
         <ds:KeyInfo>{body}</ds:KeyInfo>\
         <xenc:CipherData><xenc:CipherValue>AAAA</xenc:CipherValue></xenc:CipherData>\
         </xenc:EncryptedData></saml:EncryptedAssertion>"
    ));
    println!("F2 xml bytes={} keys={limit}", xml.len());
    let started = Instant::now();
    let result = check_xml(&xml);
    let elapsed = started.elapsed();
    println!("F2 keys={limit} elapsed={elapsed:?} outcome={result:?}");
    match result {
        Err(Error::Limit { .. }) => {}
        other => panic!(
            "an EncryptedKey flood must be refused by a limit before decryption, got {other:?}"
        ),
    }
    assert!(
        elapsed < Duration::from_millis(400),
        "EncryptedKey flood took {elapsed:?}; the pre-scan must refuse it before trying the keys"
    );
}

// --- F3: many attributes on one element ---------------------------------------

#[test]
fn rev16_dos_many_attributes_is_refused_without_quadratic_parse() {
    let small_attrs = 2000usize;
    let big_attrs = 30_000usize;
    let build = |count: usize| {
        let mut attrs = String::new();
        for index in 0..count {
            attrs.push_str(&format!(" a{index}=\"{index}\""));
        }
        format!(
            "<samlp:Response xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
             xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\"{attrs}>\
             <saml:Issuer>{IDP_ENTITY}</saml:Issuer></samlp:Response>"
        )
    };
    let small = build(small_attrs);
    let big = build(big_attrs);

    let started = Instant::now();
    let small_result = check_xml(&small);
    let small_elapsed = started.elapsed();

    let started = Instant::now();
    let big_result = check_xml(&big);
    let big_elapsed = started.elapsed();

    println!(
        "F3 attrs small={} {:?} big={} {:?} outcome={big_result:?}",
        small_attrs, small_elapsed, big_attrs, big_elapsed
    );
    assert!(small_result.is_err());
    match big_result {
        Err(Error::Limit { .. }) => {}
        other => panic!("many attributes must be refused by a limit, got {other:?}"),
    }
    assert!(
        big_elapsed < Duration::from_millis(600),
        "30,000 attributes took {big_elapsed:?}; the pre-scan must refuse them before roxmltree parses"
    );
}

// --- F4: oversized XML parsed before the library limit -----------------------

#[test]
fn rev16_dos_oversized_xml_is_refused_before_parsing() {
    let small = response_with_body(&format!(
        "<saml:Assertion xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\" \
         ID=\"_a\" Version=\"2.0\" IssueInstant=\"2026-01-15T11:59:30Z\">\
         <saml:Issuer>{IDP_ENTITY}</saml:Issuer></saml:Assertion>"
    ));
    let mut big = String::from(
        "<samlp:Response xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
         xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\">",
    );
    while big.len() < 4_000_000 {
        big.push_str("<a/>");
    }
    big.push_str("</samlp:Response>");
    println!("F4 xml small={} bytes big={} bytes", small.len(), big.len());

    let started = Instant::now();
    let _ = check_xml(&small);
    let small_elapsed = started.elapsed();

    let started = Instant::now();
    let big_result = check_xml(&big);
    let big_elapsed = started.elapsed();
    println!("F4 small={small_elapsed:?} big={big_elapsed:?} outcome={big_result:?}");
    assert!(
        big_result.is_err(),
        "an oversized XML answer must be refused"
    );
    assert!(
        big_elapsed < Duration::from_millis(300),
        "4 MB XML took {big_elapsed:?}; it must be refused before decoding/parsing"
    );
}

// --- F6: logout response may not be used twice after retention ---------------

#[test]
fn rev16_logout_response_cannot_be_reused_after_retention_expiry() {
    let settings = settings();
    let clock_seconds = Arc::new(AtomicU64::new(1_768_478_400));
    let clock = clock_seconds.clone();
    let mut store = MemoryStore::with_clock(move || {
        SystemTime::UNIX_EPOCH + Duration::from_secs(clock.load(Ordering::Relaxed))
    });
    let mut snapshot = PendingLogoutRequestSnapshot::new("_logout-req-1", IDP_ENTITY, "redirect");
    snapshot.relay_state = Some("sp-logout-state".into());
    let pending = PendingLogoutRequest::from_snapshot(snapshot).expect("pending logout");
    let query = data("logout_response_redirect.txt");
    let first = check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(query.trim()),
        &mut store,
        now(),
    );
    println!("F6 inside retention: {first:?}");
    first.expect("first logout response is accepted");

    // Same saved pending request and same signed LogoutResponse, well after
    // the old replay retention window.
    clock_seconds.store(1_768_478_400 + 421, Ordering::Relaxed);
    let after = at(421);
    let second = check_logout_response(
        &settings,
        &pending,
        MessageInput::Redirect(query.trim()),
        &mut store,
        after,
    );
    println!("F6 after retention: {second:?}");
    assert!(
        second.is_err(),
        "the same LogoutResponse was accepted again after retention: {second:?}"
    );
}
