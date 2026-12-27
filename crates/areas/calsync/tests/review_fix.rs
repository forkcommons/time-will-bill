mod common;

use std::sync::{Arc, Mutex};

use base64::Engine;
use common::*;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use twb_core::rusqlite::params;
use twb_core::serde_json::json;

const CERT_A: &str = "MIIBhTCCASugAwIBAgIUHdqAvyhMGZORv6vdwgJ0idJ3vJ8wCgYIKoZIzj0EAwIwGDEWMBQGA1UEAwwNY2FsZW5kYXIudGVzdDAeFw0yNjEyMjcwMjA5MDZaFw0zNjEyMjQwMjA5MDZaMBgxFjAUBgNVBAMMDWNhbGVuZGFyLnRlc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAARb24hXQmVJ22jvf9JzoGYXtv1tJGpKHShxic1wh7NRDXG9nqK7CCLDxQwFQf6mIU0t3fw+khkrNkWFbtIIPMYio1MwUTAdBgNVHQ4EFgQUn3Sx3SNJ6+1A5zrYayqzZwSVUicwHwYDVR0jBBgwFoAUn3Sx3SNJ6+1A5zrYayqzZwSVUicwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNIADBFAiEA9i9n+DJbNgitD/RecLqRP+CErpzRIUFKCoT7kqSsN5MCIBBePyPYyYde8nF1WD2SFdv4tFiSWRbDSQZBXTtCze+H";
const KEY_A: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgSOSWJsFOIAeyfS2fF+1EcZk64N7PFEGehAYLpj1hlz2hRANCAARb24hXQmVJ22jvf9JzoGYXtv1tJGpKHShxic1wh7NRDXG9nqK7CCLDxQwFQf6mIU0t3fw+khkrNkWFbtIIPMYi";
const CERT_B: &str = "MIIBhTCCASugAwIBAgIUN+X4jNrvJDVhTJAFOQfRot1ESjAwCgYIKoZIzj0EAwIwGDEWMBQGA1UEAwwNY2FsZW5kYXIudGVzdDAeFw0yNjEyMjcwMjA5MDZaFw0zNjEyMjQwMjA5MDZaMBgxFjAUBgNVBAMMDWNhbGVuZGFyLnRlc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAATURK4edL0zyoV7G5o4bJhXPSOfImE4k93aDAdkM9xA5qR8r5mcfPx7cLpXI2wTaz/VUqU7yoG8JKp9wwHrbT1Eo1MwUTAdBgNVHQ4EFgQUdgvgY5KPkeY4Wuup6oKJhzKZUXcwHwYDVR0jBBgwFoAUdgvgY5KPkeY4Wuup6oKJhzKZUXcwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNIADBFAiAiHw8xATct3QMlOF6RptS1kF7IP2jwldVVpygUOfeH9AIhAMi4auwY9ipzIRPz7wfA1aXFGEG5qkfa7NA/UejEHaR1";
const KEY_B: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg/GmsbQcCcxkwy8Kr+JvW3XeQWy1vKHJBTyR/iAHCTvGhRANCAATURK4edL0zyoV7G5o4bJhXPSOfImE4k93aDAdkM9xA5qR8r5mcfPx7cLpXI2wTaz/VUqU7yoG8JKp9wwHrbT1E";

#[tokio::test]
async fn accept_all_with_an_integration_id_leaves_other_calendars_alone() {
    let app = app().await;
    let ann = app.member().await;
    let (project_id, _task) = seed_project(&app, &ann).await;
    let uid = ann.user_id;
    let (first, second) = app
        .write(move |tx| {
            let now = "2026-03-01T08:00:00Z";
            let settings = json!({"default_project_id": project_id}).to_string();
            let mut ids = Vec::new();
            for (provider, ext, title) in [
                ("ics_file", "one", "Meeting One"),
                ("ics_file", "two", "Meeting Two"),
            ] {
                tx.execute(
                    "INSERT INTO calendar_integrations (user_id, provider, access_token, sync_settings, is_active, created_at, updated_at)
                     VALUES (?1, ?2, '', ?3, 1, ?4, ?4)",
                    params![uid, provider, settings, now],
                )?;
                let integration_id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO calendar_proposals (integration_id, user_id, provider, external_id, title,
                         start_time, end_time, all_day, status, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, '2026-03-02T09:00:00Z', '2026-03-02T10:00:00Z', 0, 'proposed', ?6, ?6)",
                    params![integration_id, uid, provider, ext, title, now],
                )?;
                ids.push(tx.last_insert_rowid());
            }
            Ok((ids[0], ids[1]))
        })
        .await;
    let first_accept = ann
        .post(
            &format!("{PROPOSALS}/accept-all"),
            json!({"integration_id": first}),
        )
        .await;
    assert_eq!(first_accept.status, 200, "{}", first_accept.json);
    assert_eq!(first_accept.json["accepted"], 1, "{}", first_accept.json);
    assert_eq!(first_accept.json["integration_id"], first);
    let statuses: Vec<(i64, String)> = app
        .read(move |r| {
            let mut q = r.prepare("SELECT id, status FROM calendar_proposals ORDER BY id")?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(
        statuses,
        vec![
            (first, "accepted".to_owned()),
            (second, "proposed".to_owned())
        ]
    );
    let rest = ann
        .post(&format!("{PROPOSALS}/accept-all"), json!({}))
        .await;
    assert_eq!(rest.status, 200, "{}", rest.json);
    assert_eq!(rest.json["accepted"], 1, "{}", rest.json);
}

#[tokio::test]
async fn calendar_choices_show_only_projects_the_person_may_see() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let admin_id = admin.user_id;
    let member_id = member.user_id;
    let (visible, hidden) = app
        .write(move |tx| {
            let now = "2026-03-01T08:00:00Z";
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Own Client', 'active', ?1, ?2, ?2)",
                params![member_id, now],
            )?;
            let own_client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Own Visible Project', ?1, 'active', ?2, ?3, ?3)",
                params![own_client, member_id, now],
            )?;
            let visible = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Hidden Client', 'active', ?1, ?2, ?2)",
                params![admin_id, now],
            )?;
            let hidden_client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Hidden Project', ?1, 'active', ?2, ?3, ?3)",
                params![hidden_client, admin_id, now],
            )?;
            Ok((visible, tx.last_insert_rowid()))
        })
        .await;
    let _ = hidden;
    let reply = member.get(&format!("{INTEGRATIONS}/choices")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let ids: Vec<i64> = reply.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![visible]);
}

struct TlsServer {
    port: u16,
    which: Arc<Mutex<u8>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TlsServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn server_config(cert_b64: &str, key_b64: &str) -> rustls::ServerConfig {
    let engine = base64::engine::general_purpose::STANDARD;
    let cert = engine.decode(cert_b64).unwrap();
    let key = engine.decode(key_b64).unwrap();
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(cert)],
            rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
                key,
            )),
        )
        .unwrap()
}

async fn start_tls_server() -> TlsServer {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let which = Arc::new(Mutex::new(0u8));
    let flag = which.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let flag = flag.clone();
            tokio::spawn(async move {
                let index = *flag.lock().unwrap();
                let (cert, key) = if index == 0 {
                    (CERT_A, KEY_A)
                } else {
                    (CERT_B, KEY_B)
                };
                let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_config(cert, key)));
                let Ok(mut stream) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    match stream.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                let body = r#"<d:multistatus xmlns:d="DAV:"/>"#;
                let response = format!(
                    "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    TlsServer { port, which, task }
}

fn fingerprints(cert_b64: &str) -> (String, String) {
    let der = base64::engine::general_purpose::STANDARD
        .decode(cert_b64)
        .unwrap();
    let hex: String = Sha256::digest(&der)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let shown = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| String::from_utf8_lossy(pair).to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join(":");
    (hex, shown)
}

#[tokio::test]
async fn a_self_made_certificate_needs_the_admin_and_is_kept_for_that_one_address() {
    let app = app().await;
    let ann = app.member().await;
    let admin = app.admin().await;
    set_setting(&app, "allow_private_addresses", "true").await;
    let server = start_tls_server().await;
    let (fp_a_hex, fp_a) = fingerprints(CERT_A);
    let (fp_b_hex, fp_b) = fingerprints(CERT_B);
    let address = format!("127.0.0.1:{}", server.port);
    let calendar_url = format!("https://127.0.0.1:{}/dav/work/", server.port);
    let saved = ann
        .post(
            &format!("{INTEGRATIONS}/caldav"),
            json!({
                "server_url": null,
                "calendar_url": calendar_url,
                "calendar_name": "Work",
                "username": "ann",
                "password": "caldav-password",
                "auto_sync": false,
                "verify_ssl": false
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let id = saved.json["integration"]["id"].as_i64().unwrap();

    // verify_ssl false does not switch TLS checks off: the fingerprint is shown, never saved alone.
    let before = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(before.status, 200, "{}", before.json);
    assert_eq!(before.json["success"], false, "{}", before.json);
    let text = before.json["message"].as_str().unwrap();
    assert!(text.contains(&fp_a), "{text}");
    assert!(text.contains("not trusted"), "{text}");
    let detail = ann.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert!(
        detail.json["integration"]["sync_settings"]["trusted_cert_fingerprint"].is_null(),
        "{}",
        detail.json
    );

    // Only an administrator can say yes.
    let denied = ann
        .post(
            &format!("{INTEGRATIONS}/{id}/trust-certificate"),
            json!({"fingerprint": fp_a}),
        )
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    let preview = admin.get(&format!("{INTEGRATIONS}/{id}/certificate")).await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["fingerprint"], fp_a);
    assert_eq!(preview.json["address"], address);
    let wrong = admin
        .post(
            &format!("{INTEGRATIONS}/{id}/trust-certificate"),
            json!({"fingerprint": fp_b}),
        )
        .await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
    assert!(wrong.json["fields"]["fingerprint"].is_string());
    let trusted = admin
        .post(
            &format!("{INTEGRATIONS}/{id}/trust-certificate"),
            json!({"fingerprint": fp_a}),
        )
        .await;
    assert_eq!(trusted.status, 200, "{}", trusted.json);
    assert_eq!(
        trusted.json["integration"]["sync_settings"]["trusted_cert_fingerprint"],
        fp_a_hex
    );
    assert_eq!(
        trusted.json["integration"]["sync_settings"]["trusted_cert_address"],
        address
    );
    let after = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(after.status, 200, "{}", after.json);
    assert_eq!(after.json["success"], true, "{}", after.json);

    // The certificate changes: the sync stops and asks again; the old fingerprint stays until then.
    *server.which.lock().unwrap() = 1;
    let changed = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["success"], false, "{}", changed.json);
    let text = changed.json["message"].as_str().unwrap();
    assert!(text.contains("changed"), "{text}");
    assert!(text.contains(&fp_b), "{text}");
    let detail = ann.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(
        detail.json["integration"]["sync_settings"]["trusted_cert_fingerprint"],
        fp_a_hex
    );
    let old_again = admin
        .post(
            &format!("{INTEGRATIONS}/{id}/trust-certificate"),
            json!({"fingerprint": fp_a}),
        )
        .await;
    assert_eq!(old_again.status, 400, "{}", old_again.json);
    let trusted_new = admin
        .post(
            &format!("{INTEGRATIONS}/{id}/trust-certificate"),
            json!({"fingerprint": fp_b}),
        )
        .await;
    assert_eq!(trusted_new.status, 200, "{}", trusted_new.json);
    assert_eq!(
        trusted_new.json["integration"]["sync_settings"]["trusted_cert_fingerprint"],
        fp_b_hex
    );
    let final_test = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(final_test.status, 200, "{}", final_test.json);
    assert_eq!(final_test.json["success"], true, "{}", final_test.json);
}
