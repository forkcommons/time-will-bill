//! LDAP sign-in, provisioning, the admin doors and TLS (LDAPS and StartTLS), against a small
//! stand-in LDAP server on 127.0.0.1.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use common::*;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use twb_core::serde_json::{Value, json};

#[derive(Clone)]
struct TestUser {
    dn: String,
    uid: String,
    mail: String,
    given: String,
    sn: String,
    password: String,
}

#[derive(Default)]
struct LdapState {
    bind_dn: String,
    bind_password: String,
    users: Vec<TestUser>,
    groups: HashMap<String, Vec<String>>,
    /// Binds that arrived on a connection before StartTLS upgraded it.
    cleartext_binds: usize,
}

fn message_op_tag(content: &[u8]) -> Option<u8> {
    let mut cursor = Cursor::new(content);
    let _id = cursor.int().ok()?;
    let (tag, _) = cursor.tlv().ok()?;
    Some(tag)
}

impl LdapState {
    fn user_by_login(&self, attr: &str, value: &str) -> Option<&TestUser> {
        let attr = attr.to_ascii_lowercase();
        let value = value.to_ascii_lowercase();
        self.users.iter().find(|u| match attr.as_str() {
            "uid" => u.uid.to_ascii_lowercase() == value,
            "mail" => u.mail.to_ascii_lowercase() == value,
            _ => false,
        })
    }
    fn user_by_dn(&self, dn: &str) -> Option<&TestUser> {
        self.users.iter().find(|u| u.dn.eq_ignore_ascii_case(dn))
    }
}

struct TestLdap {
    port: u16,
    state: Arc<Mutex<LdapState>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestLdap {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn der_len(len: usize) -> Vec<u8> {
    if len < 128 {
        vec![len as u8]
    } else {
        let mut bytes = Vec::new();
        let mut n = len;
        while n > 0 {
            bytes.push((n & 0xff) as u8);
            n >>= 8;
        }
        bytes.reverse();
        let mut out = vec![0x80 | bytes.len() as u8];
        out.extend(bytes);
        out
    }
}

fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(der_len(content.len()));
    out.extend_from_slice(content);
    out
}

fn der_int(v: i64) -> Vec<u8> {
    let mut n = v;
    let mut bytes = Vec::new();
    if n == 0 {
        bytes.push(0);
    }
    while n != 0 {
        bytes.push((n & 0xff) as u8);
        n >>= 8;
    }
    bytes.reverse();
    if bytes[0] & 0x80 != 0 {
        bytes.insert(0, 0);
    }
    tlv(0x02, &bytes)
}

fn ldap_message(id: i64, op: Vec<u8>) -> Vec<u8> {
    let mut content = der_int(id);
    content.extend(op);
    tlv(0x30, &content)
}

fn result_op(tag: u8, code: u8, diagnostic: &str) -> Vec<u8> {
    let mut content = tlv(0x0a, &[code]);
    content.extend(tlv(0x04, b""));
    content.extend(tlv(0x04, diagnostic.as_bytes()));
    tlv(tag, &content)
}

fn search_entry(id: i64, dn: &str, attrs: &[(String, Vec<String>)]) -> Vec<u8> {
    let mut body = tlv(0x04, dn.as_bytes());
    let mut list = Vec::new();
    for (name, values) in attrs {
        let mut partial = tlv(0x04, name.as_bytes());
        let mut vals = Vec::new();
        for value in values {
            vals.extend(tlv(0x04, value.as_bytes()));
        }
        partial.extend(tlv(0x31, &vals));
        list.extend(tlv(0x30, &partial));
    }
    body.extend(tlv(0x30, &list));
    ldap_message(id, tlv(0x64, &body))
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn byte(&mut self) -> std::io::Result<u8> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| std::io::Error::other("short"))?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, len: usize) -> std::io::Result<&'a [u8]> {
        if self.pos + len > self.data.len() {
            return Err(std::io::Error::other("short"));
        }
        let out = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(out)
    }
    fn length(&mut self) -> std::io::Result<usize> {
        let first = self.byte()?;
        if first & 0x80 == 0 {
            return Ok(first as usize);
        }
        let count = (first & 0x7f) as usize;
        let mut len = 0usize;
        for _ in 0..count {
            len = (len << 8) | self.byte()? as usize;
        }
        Ok(len)
    }
    fn tlv(&mut self) -> std::io::Result<(u8, &'a [u8])> {
        let tag = self.byte()?;
        let len = self.length()?;
        Ok((tag, self.take(len)?))
    }
    fn int(&mut self) -> std::io::Result<i64> {
        let (tag, content) = self.tlv()?;
        if tag != 0x02 {
            return Err(std::io::Error::other("not int"));
        }
        let mut value = 0i64;
        for b in content {
            value = (value << 8) | *b as i64;
        }
        Ok(value)
    }
    fn octet(&mut self) -> std::io::Result<String> {
        let (tag, content) = self.tlv()?;
        if tag != 0x04 {
            return Err(std::io::Error::other("not octet"));
        }
        Ok(String::from_utf8_lossy(content).into_owned())
    }
}

fn parse_filter(tag: u8, content: &[u8], eq: &mut Vec<(String, String)>) {
    match tag {
        0xa0 | 0xa1 => {
            let mut pos = 0;
            while pos < content.len() {
                let t = content[pos];
                pos += 1;
                let mut len = content[pos] as usize;
                pos += 1;
                if content[pos - 1] & 0x80 != 0 {
                    let count = content[pos - 1] & 0x7f;
                    len = 0;
                    for _ in 0..count {
                        len = (len << 8) | content[pos] as usize;
                        pos += 1;
                    }
                }
                parse_filter(t, &content[pos..pos + len], eq);
                pos += len;
            }
        }
        0xa3 => {
            let mut c = Cursor::new(content);
            if let (Ok(attr), Ok(value)) = (c.octet(), c.octet()) {
                eq.push((attr.to_ascii_lowercase(), value));
            }
        }
        _ => {}
    }
}

async fn read_message<S: AsyncRead + Unpin>(stream: &mut S) -> std::io::Result<Option<Vec<u8>>> {
    let mut tag = [0u8; 1];
    if stream.read_exact(&mut tag).await.is_err() {
        return Ok(None);
    }
    if tag[0] != 0x30 {
        return Err(std::io::Error::other("not a message"));
    }
    let mut first = [0u8; 1];
    stream.read_exact(&mut first).await?;
    let len = if first[0] & 0x80 == 0 {
        first[0] as usize
    } else {
        let count = (first[0] & 0x7f) as usize;
        let mut bytes = vec![0u8; count];
        stream.read_exact(&mut bytes).await?;
        let mut len = 0usize;
        for b in bytes {
            len = (len << 8) | b as usize;
        }
        len
    };
    let mut content = vec![0u8; len];
    stream.read_exact(&mut content).await?;
    Ok(Some(content))
}

enum Reply {
    None,
    Messages(Vec<Vec<u8>>),
    StartTls(Vec<u8>),
}

fn handle_op(content: &[u8], state: &LdapState) -> std::io::Result<Reply> {
    let mut cursor = Cursor::new(content);
    let id = cursor.int()?;
    let (tag, body) = cursor.tlv()?;
    match tag {
        0x42 => Ok(Reply::None),
        0x60 => {
            let mut b = Cursor::new(body);
            let _version = b.int()?;
            let name = b.octet()?;
            let (auth_tag, password) = b.tlv()?;
            let password = String::from_utf8_lossy(password).into_owned();
            let ok = auth_tag == 0x80
                && ((name.eq_ignore_ascii_case(&state.bind_dn) && password == state.bind_password)
                    || state
                        .user_by_dn(&name)
                        .is_some_and(|u| u.password == password));
            Ok(Reply::Messages(vec![ldap_message(
                id,
                result_op(
                    0x61,
                    if ok { 0 } else { 49 },
                    if ok { "" } else { "credentials" },
                ),
            )]))
        }
        0x63 => {
            let mut b = Cursor::new(body);
            let _base = b.octet()?;
            let _scope = b.tlv()?;
            let _deref = b.tlv()?;
            let _size = b.int()?;
            let _time = b.int()?;
            let _types = b.tlv()?;
            let (filter_tag, filter_body) = b.tlv()?;
            let mut eq = Vec::new();
            parse_filter(filter_tag, filter_body, &mut eq);
            let mut messages = Vec::new();
            let cn = eq.iter().find(|(k, _)| k == "cn").map(|(_, v)| v.clone());
            let member = eq
                .iter()
                .find(|(k, _)| k == "member")
                .map(|(_, v)| v.clone());
            if let (Some(cn), Some(member)) = (cn, member) {
                if state
                    .groups
                    .get(&cn)
                    .is_some_and(|members| members.iter().any(|m| m.eq_ignore_ascii_case(&member)))
                {
                    messages.push(search_entry(id, &format!("cn={cn}"), &[]));
                }
            } else if let Some((attr, value)) = eq
                .iter()
                .find(|(k, _)| k != "objectclass")
                .map(|(k, v)| (k.clone(), v.clone()))
            {
                if let Some(user) = state.user_by_login(&attr, &value) {
                    messages.push(search_entry(
                        id,
                        &user.dn,
                        &[
                            ("uid".into(), vec![user.uid.clone()]),
                            ("mail".into(), vec![user.mail.clone()]),
                            ("givenName".into(), vec![user.given.clone()]),
                            ("sn".into(), vec![user.sn.clone()]),
                        ],
                    ));
                }
            } else {
                for (index, _user) in state.users.iter().enumerate() {
                    messages.push(search_entry(id, &format!("cn=user{index}"), &[]));
                }
            }
            messages.push(ldap_message(id, result_op(0x65, 0, "")));
            Ok(Reply::Messages(messages))
        }
        0x77 => Ok(Reply::StartTls(ldap_message(id, result_op(0x78, 0, "")))),
        _ => Ok(Reply::Messages(vec![ldap_message(
            id,
            result_op(0x65, 1, "unsupported"),
        )])),
    }
}

async fn handle_tls<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    state: Arc<Mutex<LdapState>>,
) -> std::io::Result<()> {
    loop {
        let Some(content) = read_message(&mut stream).await? else {
            return Ok(());
        };
        let reply = {
            let state = state.lock().unwrap();
            handle_op(&content, &state)?
        };
        match reply {
            Reply::None => return Ok(()),
            Reply::Messages(messages) => {
                for message in messages {
                    stream.write_all(&message).await?;
                }
            }
            Reply::StartTls(message) => {
                stream.write_all(&message).await?;
            }
        }
        stream.flush().await?;
    }
}

async fn handle_plain(
    mut tcp: tokio::net::TcpStream,
    state: Arc<Mutex<LdapState>>,
    tls: Option<TlsAcceptor>,
) -> std::io::Result<()> {
    let refuse_plain_bind = tls.is_some();
    loop {
        let Some(content) = read_message(&mut tcp).await? else {
            return Ok(());
        };
        if refuse_plain_bind && message_op_tag(&content) == Some(0x60) {
            // A StartTLS server never takes a bind before the TLS upgrade.
            state.lock().unwrap().cleartext_binds += 1;
            return Err(std::io::Error::other("clear text bind refused"));
        }
        let reply = {
            let state = state.lock().unwrap();
            handle_op(&content, &state)?
        };
        match reply {
            Reply::None => return Ok(()),
            Reply::Messages(messages) => {
                for message in messages {
                    tcp.write_all(&message).await?;
                }
            }
            Reply::StartTls(message) => {
                tcp.write_all(&message).await?;
                tcp.flush().await?;
                let Some(acceptor) = tls else {
                    return Ok(());
                };
                let upgraded = acceptor.accept(tcp).await?;
                return handle_tls(upgraded, state).await;
            }
        }
        tcp.flush().await?;
    }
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

fn server_tls() -> TlsAcceptor {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let cert = std::fs::read_to_string(dir.join("test_cert.pem")).expect("cert");
    let key = std::fs::read_to_string(dir.join("test_key.pem")).expect("key");
    let cert_der = rustls::pki_types::CertificateDer::from(pem_der(&cert, "CERTIFICATE"));
    let key_der = rustls::pki_types::PrivateKeyDer::Pkcs8(
        rustls::pki_types::PrivatePkcs8KeyDer::from(pem_der(&key, "PRIVATE KEY")),
    );
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .expect("cert");
    TlsAcceptor::from(Arc::new(config))
}

async fn start_ldap(mode: &str, state: LdapState) -> TestLdap {
    let state = Arc::new(Mutex::new(state));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let state_for_task = state.clone();
    let mode = mode.to_owned();
    let task = tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let state = state_for_task.clone();
            let mode = mode.clone();
            tokio::spawn(async move {
                let _ = match mode.as_str() {
                    "ldaps" => {
                        let acceptor = server_tls();
                        match acceptor.accept(tcp).await {
                            Ok(tls) => handle_tls(tls, state).await,
                            Err(_) => Ok(()),
                        }
                    }
                    "starttls" => handle_plain(tcp, state, Some(server_tls())).await,
                    _ => handle_plain(tcp, state, None).await,
                };
            });
        }
    });
    TestLdap { port, state, task }
}

fn base_state() -> LdapState {
    let alice_dn = "uid=alice,ou=users,dc=example,dc=com";
    let bob_dn = "uid=bob,ou=users,dc=example,dc=com";
    let mut groups = HashMap::new();
    groups.insert("staff".to_owned(), vec![alice_dn.to_owned()]);
    groups.insert("admins".to_owned(), vec![alice_dn.to_owned()]);
    LdapState {
        bind_dn: "cn=reader,dc=example,dc=com".into(),
        bind_password: "reader-secret".into(),
        users: vec![
            TestUser {
                dn: alice_dn.into(),
                uid: "alice".into(),
                mail: "alice@example.test".into(),
                given: "Alice".into(),
                sn: "Example".into(),
                password: "good".into(),
            },
            TestUser {
                dn: bob_dn.into(),
                uid: "bob".into(),
                mail: "bob@example.test".into(),
                given: "Bob".into(),
                sn: "Outside".into(),
                password: "pw".into(),
            },
        ],
        groups,
        cleartext_binds: 0,
    }
}

async fn configure_ldap(app: &twb_core::testing::TestApp, port: u16) {
    set(app, "auth_method", "ldap").await;
    set(app, "allow_private_addresses", "true").await;
    set(app, "ldap_host", "127.0.0.1").await;
    set(app, "ldap_port", &port.to_string()).await;
    set(app, "ldap_bind_dn", "cn=reader,dc=example,dc=com").await;
    set_secret(app, "ldap_bind_password", "reader-secret").await;
    set(app, "ldap_base_dn", "dc=example,dc=com").await;
    set(app, "ldap_user_dn", "ou=users").await;
    set(app, "ldap_user_object_class", "inetOrgPerson").await;
    set(app, "ldap_user_login_attr", "uid").await;
    set(app, "ldap_user_email_attr", "mail").await;
    set(app, "ldap_user_fname_attr", "givenName").await;
    set(app, "ldap_user_lname_attr", "sn").await;
    set(app, "ldap_group_dn", "ou=groups").await;
    set(app, "ldap_group_object_class", "groupOfNames").await;
    set(app, "ldap_timeout", "5").await;
}

#[tokio::test]
async fn ldap_sign_in_syncs_users_groups_and_attributes() {
    let app = app().await;
    let seed_admin = app.admin().await;
    let server = start_ldap("plain", base_state()).await;
    configure_ldap(&app, server.port).await;
    set(&app, "ldap_required_group", "staff").await;
    set(&app, "ldap_admin_group", "admins").await;
    let anonymous = app.anonymous();

    // Right password: user created, linked with LDAP, promoted by the admin group.
    let reply = anonymous
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "  Alice ", "password": "good", "remember": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let token = session_token(&reply).expect("session cookie");
    let cookie_client = client_with_session(&app, &token);
    let me = ok_json(cookie_client.get("/api/v1/me").await, 200).await;
    assert_eq!(me["user"]["username"], "alice");
    assert_eq!(me["user"]["auth_provider"], "ldap");
    assert_eq!(me["user"]["is_admin"], true);

    let (provider, email, full_name, role): (String, String, String, String) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT auth_provider, email, full_name, role FROM users WHERE username = 'alice'",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )?)
        })
        .await;
    assert_eq!(provider, "ldap");
    assert_eq!(email, "alice@example.test");
    assert_eq!(full_name, "Alice Example");
    assert_eq!(role, "admin");

    // Wrong password and unknown name give the same generic message, without the word LDAP.
    for body in [
        json!({"username": "alice", "password": "wrong"}),
        json!({"username": "nobody", "password": "good"}),
        json!({"username": "alice", "password": ""}),
    ] {
        let reply = anonymous.post("/api/v1/auth/ldap", body).await;
        assert_eq!(reply.status, 401);
        assert_eq!(reply.json["error"], "Wrong user name or password.");
        assert!(!reply.text().to_ascii_lowercase().contains("ldap"));
    }

    // The required group blocks Bob until he is added to it.
    let reply = anonymous
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "bob", "password": "pw"}),
        )
        .await;
    assert_eq!(reply.status, 401);
    server
        .state
        .lock()
        .unwrap()
        .groups
        .get_mut("staff")
        .unwrap()
        .push("uid=bob,ou=users,dc=example,dc=com".into());
    let reply = anonymous
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "bob", "password": "pw"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());

    // Changed attributes are written on the next sign-in.
    server
        .state
        .lock()
        .unwrap()
        .users
        .iter_mut()
        .find(|u| u.uid == "alice")
        .unwrap()
        .given = "Alicia".into();
    let reply = anonymous
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "alice", "password": "good"}),
        )
        .await;
    assert_eq!(reply.status, 200);
    let full_name: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT full_name FROM users WHERE username = 'alice'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(full_name, "Alicia Example");

    // Leaving the admin group takes the admin role away (another admin exists).
    server
        .state
        .lock()
        .unwrap()
        .groups
        .insert("admins".into(), Vec::new());
    let reply = anonymous
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "alice", "password": "good"}),
        )
        .await;
    assert_eq!(reply.status, 200);
    let (role, is_admin_role): (String, bool) = app
        .read(|r| {
            let role: String =
                r.query_row("SELECT role FROM users WHERE username = 'alice'", [], |x| x.get(0))?;
            let has_admin: bool = r.query_row(
                "SELECT EXISTS (SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                 JOIN users u ON u.id = ur.user_id WHERE u.username = 'alice' AND ro.name = 'admin')",
                [],
                |x| x.get(0),
            )?;
            Ok((role, has_admin))
        })
        .await;
    assert_eq!(role, "user");
    assert!(!is_admin_role);
    let _ = seed_admin;
}

#[tokio::test]
async fn ldap_does_not_demote_the_last_administrator() {
    let app = app().await;
    let seed_admin = app.admin().await;
    let server = start_ldap("plain", base_state()).await;
    configure_ldap(&app, server.port).await;
    set(&app, "ldap_admin_group", "admins").await;
    let anonymous = app.anonymous();
    // Alice becomes an admin through the group.
    let reply = anonymous
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "alice", "password": "good"}),
        )
        .await;
    assert_eq!(reply.status, 200);
    // Take the local seed admin out of play: Alice is now the last active admin.
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET role = 'user', is_active = 0 WHERE id = ?1",
            [seed_admin.user_id],
        )?;
        Ok(())
    })
    .await;
    // Even without the admin group she stays admin, so the office cannot lock itself out.
    server
        .state
        .lock()
        .unwrap()
        .groups
        .insert("admins".into(), Vec::new());
    let reply = anonymous
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "alice", "password": "good"}),
        )
        .await;
    assert_eq!(reply.status, 200);
    let role: String = app
        .read(|r| {
            Ok(
                r.query_row("SELECT role FROM users WHERE username = 'alice'", [], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(role, "admin");
}

#[tokio::test]
async fn ldap_test_connection_and_wizard_doors_follow_the_old_contract() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let server = start_ldap("plain", base_state()).await;
    configure_ldap(&app, server.port).await;

    // Stored configuration test.
    let reply = admin.post("/api/v1/sso/ldap/test", json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["message"], "Connected successfully");
    assert_eq!(reply.json["user_count"], 2);
    let reply = member.post("/api/v1/sso/ldap/test", json!({})).await;
    assert_eq!(reply.status, 403);

    // Summary used by the LDAP settings screen.
    let reply = admin.get("/api/v1/sso/ldap").await;
    let summary = ok_json(reply, 200).await;
    assert_eq!(summary["ldap_settings"]["enabled"], true);
    assert_eq!(summary["ldap_settings"]["host"], "127.0.0.1");
    assert_eq!(summary["ldap_settings"]["port"], server.port);
    assert_eq!(summary["ldap_settings"]["admin_group"], "—");
    let reply = member.get("/api/v1/sso/ldap").await;
    assert_eq!(reply.status, 403);

    let wizard = ok_json(admin.get("/api/v1/sso/ldap/wizard").await, 200).await;
    assert_eq!(wizard["auth_method"], "ldap");
    assert_eq!(wizard["ldap_host"], "127.0.0.1");
    assert_eq!(wizard["bind_password_set"], true);
    assert_eq!(wizard["ldap_user_login_attr"], "uid");

    // Wizard test with typed values.
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/test-connection",
            json!({
                "LDAP_HOST": "127.0.0.1",
                "LDAP_PORT": server.port,
                "LDAP_BIND_DN": "cn=reader,dc=example,dc=com",
                "LDAP_BIND_PASSWORD": "reader-secret",
                "LDAP_BASE_DN": "dc=example,dc=com",
                "LDAP_USER_DN": "ou=users"
            }),
        )
        .await;
    let tested = ok_json(reply, 200).await;
    assert_eq!(tested["success"], true);
    assert_eq!(tested["user_count"], 2);
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/test-connection",
            json!({
                "LDAP_HOST": "127.0.0.1",
                "LDAP_PORT": 1,
                "LDAP_BIND_DN": "cn=reader",
                "LDAP_BIND_PASSWORD": "wrong",
                "LDAP_BASE_DN": "dc=example,dc=com",
                "LDAP_TIMEOUT": 1
            }),
        )
        .await;
    let failed = ok_json(reply, 200).await;
    assert_eq!(failed["success"], false);
    assert!(failed["message"].as_str().unwrap().contains("LDAP"));
    assert!(failed["user_count"].is_null());

    // Validate.
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/validate-config",
            json!({"AUTH_METHOD": "ldap"}),
        )
        .await;
    let result = ok_json(reply, 200).await;
    assert_eq!(result["valid"], false);
    assert!(
        result["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["field"] == "LDAP_HOST")
    );
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/validate-config",
            json!({
                "LDAP_HOST": "ldap.example.com",
                "LDAP_BIND_DN": "cn=reader,dc=example,dc=com",
                "LDAP_BIND_PASSWORD": "x",
                "LDAP_BASE_DN": "dc=example,dc=com",
                "LDAP_USER_LOGIN_ATTR": "uid",
                "AUTH_METHOD": "oidc"
            }),
        )
        .await;
    assert_eq!(ok_json(reply, 200).await["valid"], false);
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/validate-config",
            json!({
                "LDAP_HOST": "ldap.example.com",
                "LDAP_BIND_DN": "cn=reader,dc=example,dc=com",
                "LDAP_BIND_PASSWORD": "secret",
                "LDAP_BASE_DN": "dc=example,dc=com",
                "LDAP_USER_LOGIN_ATTR": "uid",
                "AUTH_METHOD": "all"
            }),
        )
        .await;
    assert_eq!(ok_json(reply, 200).await["valid"], true);
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/validate-config",
            json!({"LDAP_PORT": "abc", "LDAP_TIMEOUT": "0"}),
        )
        .await;
    let result = ok_json(reply, 200).await;
    assert!(
        result["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["field"] == "LDAP_PORT")
    );
    assert!(
        result["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["field"] == "LDAP_TIMEOUT")
    );

    // Generate configuration.
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/generate-config",
            json!({"AUTH_METHOD": "oidc", "LDAP_HOST": "x"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/generate-config",
            json!({"AUTH_METHOD": "ldap", "LDAP_HOST": "", "LDAP_BIND_DN": "cn=x", "LDAP_BIND_PASSWORD": "p", "LDAP_BASE_DN": "dc=x"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "LDAP_HOST is required");
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/generate-config",
            json!({
                "AUTH_METHOD": "ldap",
                "LDAP_HOST": "ldap.example.com",
                "LDAP_PORT": 636,
                "LDAP_USE_SSL": true,
                "LDAP_USE_TLS": false,
                "LDAP_BIND_DN": "cn=reader,dc=example,dc=com",
                "LDAP_BIND_PASSWORD": "s3cret",
                "LDAP_BASE_DN": "dc=example,dc=com",
                "LDAP_USER_DN": "ou=users",
                "LDAP_TIMEOUT": 15,
                "LDAP_ADMIN_GROUP": "admins",
                "LDAP_REQUIRED_GROUP": ""
            }),
        )
        .await;
    let generated = ok_json(reply, 200).await;
    assert_eq!(generated["success"], true);
    let env = json_str(&generated, "env_content");
    assert!(env.contains("AUTH_METHOD=ldap"));
    assert!(env.contains("LDAP_HOST=ldap.example.com"));
    assert!(env.contains("LDAP_USE_SSL=true"));
    assert!(env.contains("LDAP_USE_TLS=false"));
    assert!(env.contains("LDAP_BIND_PASSWORD=s3cret"));
    assert!(env.contains("LDAP_PORT=636"));
    assert!(!env.contains("LDAP_REQUIRED_GROUP"));
    assert!(
        json_str(&generated, "docker_compose_content").contains("- LDAP_HOST=ldap.example.com")
    );

    // A password with a space is quoted.
    let reply = admin
        .post(
            "/api/v1/sso/ldap/wizard/generate-config",
            json!({
                "AUTH_METHOD": "ldap",
                "LDAP_HOST": "ldap.example.com",
                "LDAP_BIND_DN": "cn=reader,dc=example,dc=com",
                "LDAP_BIND_PASSWORD": "a b",
                "LDAP_BASE_DN": "dc=example,dc=com"
            }),
        )
        .await;
    let generated = ok_json(reply, 200).await;
    assert!(json_str(&generated, "env_content").contains("LDAP_BIND_PASSWORD=\"a b\""));
}

#[tokio::test]
async fn ldap_uses_tls_for_ldaps_and_starttls_and_checks_the_certificate() {
    let app = app().await;
    let admin = app.admin().await;
    let ca_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/test_ca_cert.pem")
        .to_string_lossy()
        .into_owned();

    // LDAPS: TLS from the first byte.
    let ldaps = start_ldap("ldaps", base_state()).await;
    configure_ldap(&app, ldaps.port).await;
    set(&app, "ldap_use_ssl", "true").await;
    set(&app, "ldap_tls_ca_cert_file", &ca_path).await;
    let reply = admin.post("/api/v1/sso/ldap/test", json!({})).await;
    let result = ok_json(reply, 200).await;
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(result["user_count"], 2);

    // StartTLS: plain bind refused, then the connection is upgraded before the bind.
    let starttls = start_ldap("starttls", base_state()).await;
    set(&app, "ldap_use_ssl", "false").await;
    set(&app, "ldap_use_tls", "true").await;
    set(&app, "ldap_port", &starttls.port.to_string()).await;
    let reply = admin.post("/api/v1/sso/ldap/test", json!({})).await;
    let result = ok_json(reply, 200).await;
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(result["user_count"], 2);

    // Without the CA file the self-signed certificate is refused.
    set(&app, "ldap_tls_ca_cert_file", "").await;
    let reply = admin.post("/api/v1/sso/ldap/test", json!({})).await;
    let result = ok_json(reply, 200).await;
    assert_eq!(result["success"], false, "{result}");
    assert_eq!(result["user_count"], Value::Null);
    assert!(result["message"].as_str().unwrap().contains("LDAP"));

    // Sign-in over StartTLS also works with the CA file, and the bind of the person goes over TLS
    // too: the stand-in refuses a bind that arrives before the upgrade.
    set(&app, "ldap_tls_ca_cert_file", &ca_path).await;
    set(&app, "auth_method", "ldap").await;
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "alice", "password": "good"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(
        starttls.state.lock().unwrap().cleartext_binds,
        0,
        "no bind may go out in clear text when StartTLS is set"
    );

    // StartTLS set but the TLS check fails: stop, never bind in clear text.
    set(&app, "ldap_tls_ca_cert_file", "").await;
    let reply = app
        .anonymous()
        .post(
            "/api/v1/auth/ldap",
            json!({"username": "bob", "password": "pw"}),
        )
        .await;
    assert_eq!(reply.status, 401, "{}", reply.text());
    assert_eq!(
        starttls.state.lock().unwrap().cleartext_binds,
        0,
        "never go on without TLS when StartTLS is set and fails"
    );
}

#[tokio::test]
async fn the_login_door_asks_ldap_and_gives_an_api_token() {
    let app = app().await;
    let _ = app.admin().await;
    let server = start_ldap("plain", base_state()).await;
    configure_ldap(&app, server.port).await;
    set(&app, "ldap_admin_group", "admins").await;
    let anonymous = app.anonymous();
    let reply = anonymous
        .post(
            "/api/v1/auth/login",
            json!({"username": "alice", "password": "good", "token": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let token = reply.json["token"].as_str().expect("api token").to_owned();
    assert!(token.starts_with("tt_"));
    assert!(session_token(&reply).is_some());
    let me = ok_json(
        client_with_session(&app, &session_token(&reply).unwrap())
            .get("/api/v1/me")
            .await,
        200,
    )
    .await;
    assert_eq!(me["user"]["username"], "alice");
    assert_eq!(me["user"]["auth_provider"], "ldap");

    // The API token works as a bearer token.
    let bearer = app
        .anonymous()
        .with_header("authorization", format!("Bearer {token}"))
        .without_header("x-twb");
    let reply = bearer.get("/api/v1/users/me").await;
    assert_eq!(reply.status, 200, "{}", reply.text());

    // A wrong password is the same generic refusal.
    let reply = anonymous
        .post(
            "/api/v1/auth/login",
            json!({"username": "alice", "password": "wrong"}),
        )
        .await;
    assert_eq!(reply.status, 401);
    assert_eq!(reply.json["error"], "Wrong user name or password.");
}
