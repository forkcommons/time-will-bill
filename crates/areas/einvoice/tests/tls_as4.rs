//! Native Peppol AS4 over a real two-sided TLS connection to a stand-in access point (FIXLIST 132).
//! The client presents its certificate, the stand-in asks for one and checks it against the test CA.
use std::path::Path;
use std::sync::Arc;

use base64::Engine as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::{TlsAcceptor, TlsConnector};

fn data_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn read_pem(name: &str) -> String {
    std::fs::read_to_string(data_dir().join(name)).expect("test certificate file")
}

fn pem_der(text: &str, label: &str) -> Vec<u8> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let body: String = text
        .lines()
        .skip_while(|l| l.trim() != begin)
        .skip(1)
        .take_while(|l| l.trim() != end)
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .expect("pem")
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[allow(deprecated)]
    Arc::new(rustls::crypto::ring::default_provider())
}

fn roots() -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore::empty();
    let ca = pem_der(&read_pem("ca.pem"), "CERTIFICATE");
    roots.add(CertificateDer::from(ca)).expect("add test CA");
    roots
}

fn key_der(name: &str) -> PrivateKeyDer<'static> {
    let der = pem_der(&read_pem(name), "PRIVATE KEY");
    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der))
}

fn server_config() -> rustls::ServerConfig {
    let cert = CertificateDer::from(pem_der(&read_pem("server.pem"), "CERTIFICATE"));
    let verifier =
        rustls::server::WebPkiClientVerifier::builder_with_provider(Arc::new(roots()), provider())
            .build()
            .expect("client verifier");
    rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![cert], key_der("server.key"))
        .expect("server cert")
}

fn client_config(with_certificate: bool) -> rustls::ClientConfig {
    let builder = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots());
    if with_certificate {
        let cert = CertificateDer::from(pem_der(&read_pem("client.pem"), "CERTIFICATE"));
        builder
            .with_client_auth_cert(vec![cert], key_der("client.key"))
            .expect("client cert")
    } else {
        builder.with_no_client_auth()
    }
}

/// What the stand-in received on one connection.
#[derive(Debug, Clone, Default)]
struct Seen {
    client_certificates: usize,
    content_type: String,
    body: Vec<u8>,
}

/// Reads one HTTP request (headers and content-length body) over a TLS stream.
async fn read_request(
    stream: &mut tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
) -> std::io::Result<(String, String, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed",
            ));
        }
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut length = 0usize;
    let mut content_type = String::new();
    for line in head.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-type")
        {
            content_type = value.trim().to_owned();
        }
    }
    let mut body = buffer[header_end..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(length);
    Ok((head, content_type, body))
}

/// Starts a stand-in access point for one two-sided TLS connection and returns its port.
async fn start_stand_in() -> (u16, tokio::task::JoinHandle<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let acceptor = TlsAcceptor::from(Arc::new(server_config()));
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.expect("accept");
        let mut tls = acceptor.accept(tcp).await.expect("two-sided tls handshake");
        let certificates = tls
            .get_ref()
            .1
            .peer_certificates()
            .map(|list| list.len())
            .unwrap_or(0);
        let (_, content_type, body) = read_request(&mut tls).await.expect("request");
        let seen = Seen {
            client_certificates: certificates,
            content_type,
            body,
        };
        let reply = "<Receipt><MessageId>receipt-tls-1</MessageId></Receipt>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        );
        tls.write_all(response.as_bytes()).await.expect("reply");
        tls.flush().await.expect("flush");
        let _ = tls.shutdown().await;
        seen
    });
    (port, server)
}

#[tokio::test]
async fn the_as4_message_travels_over_two_sided_tls() {
    // The product reads the same client certificate and key from files for mutual TLS.
    let cert_path = data_dir().join("client.pem");
    let key_path = data_dir().join("client.key");
    assert!(
        twb_core::http::ClientCertificate::from_files(
            cert_path.to_str().unwrap(),
            key_path.to_str().unwrap()
        )
        .expect("read certificate")
        .is_some()
    );

    let (port, server) = start_stand_in().await;
    let message = twb_einvoice::transport::build_as4_message(
        "<Invoice><cbc:Name>Müller GmbH</cbc:Name></Invoice>",
        "9915:BE111",
        "9915",
        "0088:123",
        "0088",
        "INV-TLS-1",
    );
    let connector = TlsConnector::from(Arc::new(client_config(true)));
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect");
    let server_name = rustls::pki_types::ServerName::try_from("localhost").expect("name");
    let mut tls = connector
        .connect(server_name, tcp)
        .await
        .expect("client tls");
    let head = format!(
        "POST /as4 HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: multipart/related; boundary=as4boundary; type=application/soap+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        message.len()
    );
    tls.write_all(head.as_bytes()).await.expect("head");
    tls.write_all(&message).await.expect("as4 body");
    tls.flush().await.expect("flush");
    let mut response = Vec::new();
    tls.read_to_end(&mut response).await.expect("response");
    let response = String::from_utf8_lossy(&response);
    assert!(response.contains("200 OK"), "{response}");
    assert!(response.contains("receipt-tls-1"), "{response}");
    let seen = server.await.expect("server task");
    assert_eq!(
        seen.client_certificates, 1,
        "the stand-in saw the client's certificate"
    );
    assert!(seen.content_type.starts_with("multipart/related"));
    let body = String::from_utf8_lossy(&seen.body);
    assert!(body.contains("application/soap+xml"));
    assert!(body.contains("application/gzip"));
    assert!(body.contains("INV-TLS-1"));
}

#[tokio::test]
async fn the_as4_send_path_uses_two_sided_tls_with_a_trusted_test_ca() {
    use twb_core::testing::TestApp;

    let app = TestApp::new(vec![twb_einvoice::area()]).await;
    app.app
        .write(|tx| tx.set_setting("allow_private_addresses", "true"))
        .await
        .expect("allow the local stand-in");
    let ca_pem = std::fs::read(data_dir().join("ca.pem")).expect("ca");
    app.app.trust_test_ca(&ca_pem).expect("test CA");

    let (port, server) = start_stand_in().await;
    let message = twb_einvoice::transport::build_as4_message(
        "<Invoice><cbc:Name>Müller GmbH</cbc:Name></Invoice>",
        "9915:BE111",
        "9915",
        "0088:123",
        "0088",
        "INV-AS4-PATH-1",
    );
    let cert_path = data_dir().join("client.pem");
    let key_path = data_dir().join("client.key");
    let url = format!("https://127.0.0.1:{port}/as4");
    let result = twb_einvoice::transport::send_as4_message(
        &app.app,
        &url,
        &message,
        10.0,
        Some(cert_path.to_str().unwrap()),
        Some(key_path.to_str().unwrap()),
    )
    .await
    .expect("the real AS4 send path");
    assert_eq!(result["status_code"], 200);
    assert!(
        result["message_id"]
            .as_str()
            .unwrap_or_default()
            .contains("receipt-tls-1")
    );

    let seen = server.await.expect("server task");
    assert_eq!(
        seen.client_certificates, 1,
        "the real send path presented the client certificate"
    );
    assert!(seen.content_type.starts_with("multipart/related"));
    let body = String::from_utf8_lossy(&seen.body);
    assert!(body.contains("application/soap+xml"));
    assert!(body.contains("application/gzip"));
    assert!(body.contains("INV-AS4-PATH-1"));
}

#[tokio::test]
async fn the_as4_send_path_trusts_no_unknown_certificate_without_a_test_ca() {
    use twb_core::testing::TestApp;

    let app = TestApp::new(vec![twb_einvoice::area()]).await;
    app.app
        .write(|tx| tx.set_setting("allow_private_addresses", "true"))
        .await
        .expect("allow the local stand-in");
    let (port, server) = start_stand_in().await;
    let message = twb_einvoice::transport::build_as4_message(
        "<Invoice/>",
        "9915:BE111",
        "9915",
        "0088:123",
        "0088",
        "INV-AS4-PATH-2",
    );
    let cert_path = data_dir().join("client.pem");
    let key_path = data_dir().join("client.key");
    let url = format!("https://127.0.0.1:{port}/as4");
    let refused = twb_einvoice::transport::send_as4_message(
        &app.app,
        &url,
        &message,
        10.0,
        Some(cert_path.to_str().unwrap()),
        Some(key_path.to_str().unwrap()),
    )
    .await;
    let error = refused.expect_err("an unknown CA is refused");
    assert!(
        error.message.contains("certificate"),
        "the refusal names the certificate: {}",
        error.message
    );
    let _ = server.await;
}

#[tokio::test]
async fn the_stand_in_refuses_a_client_without_a_certificate() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let acceptor = TlsAcceptor::from(Arc::new(server_config()));
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.expect("accept");
        acceptor.accept(tcp).await
    });
    let connector = TlsConnector::from(Arc::new(client_config(false)));
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect");
    let server_name = rustls::pki_types::ServerName::try_from("localhost").expect("name");
    let client = connector.connect(server_name, tcp).await;
    if let Ok(mut tls) = client {
        // The server may answer with a TLS alert on the first write or read.
        let head = b"POST /as4 HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n";
        let result = async {
            tls.write_all(head).await?;
            tls.flush().await?;
            let mut buffer = [0u8; 64];
            let _ = tls.read(&mut buffer).await?;
            Ok::<(), std::io::Error>(())
        }
        .await;
        assert!(
            result.is_err(),
            "a client without a certificate must be refused"
        );
    }
    let server_result = server.await.expect("server task");
    assert!(
        server_result.is_err(),
        "the stand-in must refuse a client without a certificate"
    );
}
