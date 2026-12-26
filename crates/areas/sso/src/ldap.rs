//! LDAP sign-in client and the old `LDAPService` rules (`app/services/ldap_service.py`).
//!
//! The program has no system LDAP library: this file speaks the small part of LDAPv3 the old
//! program used (simple bind, subtree search, StartTLS) over TCP or TLS.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rusqlite::OptionalExtension;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use twb_core::{Change, Reader, Result, Tx};

use crate::settings;

#[derive(Debug, Clone)]
pub struct LdapConfig {
    pub host: String,
    pub port: i64,
    pub use_ssl: bool,
    pub use_tls: bool,
    pub bind_dn: String,
    pub bind_password: String,
    pub base_dn: String,
    pub user_dn: String,
    pub user_object_class: String,
    pub user_login_attr: String,
    pub user_email_attr: String,
    pub user_fname_attr: String,
    pub user_lname_attr: String,
    pub group_dn: String,
    pub group_object_class: String,
    pub admin_group: String,
    pub required_group: String,
    pub tls_ca_cert_file: String,
    pub timeout: i64,
    /// The office allows addresses in its own network (`allow_private_addresses`).
    pub allow_private: bool,
}

impl Default for LdapConfig {
    fn default() -> Self {
        Self {
            host: "localhost".into(),
            port: 389,
            use_ssl: false,
            use_tls: false,
            bind_dn: String::new(),
            bind_password: String::new(),
            base_dn: "dc=example,dc=com".into(),
            user_dn: "ou=users".into(),
            user_object_class: "inetOrgPerson".into(),
            user_login_attr: "uid".into(),
            user_email_attr: "mail".into(),
            user_fname_attr: "givenName".into(),
            user_lname_attr: "sn".into(),
            group_dn: "ou=groups".into(),
            group_object_class: "groupOfNames".into(),
            admin_group: String::new(),
            required_group: String::new(),
            tls_ca_cert_file: String::new(),
            timeout: 10,
            allow_private: false,
        }
    }
}

impl LdapConfig {
    pub fn from_reader(r: &Reader) -> Result<Self> {
        Ok(Self {
            host: r.setting(settings::LDAP_HOST)?,
            port: r.setting(settings::LDAP_PORT)?,
            use_ssl: r.setting(settings::LDAP_USE_SSL)?,
            use_tls: r.setting(settings::LDAP_USE_TLS)?,
            bind_dn: r.setting(settings::LDAP_BIND_DN)?,
            bind_password: r.secret_setting(settings::LDAP_BIND_PASSWORD)?,
            base_dn: r.setting(settings::LDAP_BASE_DN)?,
            user_dn: r.setting(settings::LDAP_USER_DN)?,
            user_object_class: r.setting(settings::LDAP_USER_OBJECT_CLASS)?,
            user_login_attr: r.setting(settings::LDAP_USER_LOGIN_ATTR)?,
            user_email_attr: r.setting(settings::LDAP_USER_EMAIL_ATTR)?,
            user_fname_attr: r.setting(settings::LDAP_USER_FNAME_ATTR)?,
            user_lname_attr: r.setting(settings::LDAP_USER_LNAME_ATTR)?,
            group_dn: r.setting(settings::LDAP_GROUP_DN)?,
            group_object_class: r.setting(settings::LDAP_GROUP_OBJECT_CLASS)?,
            admin_group: r.setting(settings::LDAP_ADMIN_GROUP)?,
            required_group: r.setting(settings::LDAP_REQUIRED_GROUP)?,
            tls_ca_cert_file: r.setting(settings::LDAP_TLS_CA_CERT_FILE)?,
            timeout: r.setting(settings::LDAP_TIMEOUT)?,
            allow_private: r.setting("allow_private_addresses")?,
        })
    }
}

fn text_field(data: &Value, key: &str) -> String {
    match data.get(key) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// `_ldap_wizard_truthy`: true for 1, true, yes, y, on and non-zero numbers.
pub fn wizard_truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => matches!(
            text.trim().to_lowercase().as_str(),
            "1" | "true" | "yes" | "y" | "on"
        ),
        Some(Value::Null) | None => false,
        Some(_) => false,
    }
}

/// `_ldap_wizard_int`: a whole number, default when wrong, clamped to the limits.
pub fn wizard_int(value: Option<&Value>, default: i64, lo: Option<i64>, hi: Option<i64>) -> i64 {
    let parsed = match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|f| f as i64)),
        Some(Value::String(text)) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    let mut number = parsed.unwrap_or(default);
    if let Some(lo) = lo {
        number = number.max(lo);
    }
    if let Some(hi) = hi {
        number = number.min(hi);
    }
    number
}

/// `_ldap_wizard_cfg_from_json`: wizard JSON (`LDAP_*` keys) to the configuration the service uses.
pub fn wizard_cfg_from_json(data: &Value) -> LdapConfig {
    let base = LdapConfig::default();
    let or_default = |text: String, fallback: &str| {
        if text.is_empty() {
            fallback.to_owned()
        } else {
            text
        }
    };
    LdapConfig {
        host: {
            let host = text_field(data, "LDAP_HOST");
            if host.is_empty() {
                "localhost".into()
            } else {
                host
            }
        },
        port: wizard_int(data.get("LDAP_PORT"), 389, Some(1), Some(65_535)),
        use_ssl: wizard_truthy(data.get("LDAP_USE_SSL")),
        use_tls: wizard_truthy(data.get("LDAP_USE_TLS")),
        bind_dn: text_field(data, "LDAP_BIND_DN"),
        bind_password: match data.get("LDAP_BIND_PASSWORD") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        },
        base_dn: text_field(data, "LDAP_BASE_DN"),
        user_dn: text_field(data, "LDAP_USER_DN"),
        user_object_class: or_default(
            text_field(data, "LDAP_USER_OBJECT_CLASS"),
            &base.user_object_class,
        ),
        user_login_attr: or_default(
            text_field(data, "LDAP_USER_LOGIN_ATTR"),
            &base.user_login_attr,
        ),
        user_email_attr: or_default(
            text_field(data, "LDAP_USER_EMAIL_ATTR"),
            &base.user_email_attr,
        ),
        user_fname_attr: or_default(
            text_field(data, "LDAP_USER_FNAME_ATTR"),
            &base.user_fname_attr,
        ),
        user_lname_attr: or_default(
            text_field(data, "LDAP_USER_LNAME_ATTR"),
            &base.user_lname_attr,
        ),
        group_dn: text_field(data, "LDAP_GROUP_DN"),
        group_object_class: or_default(
            text_field(data, "LDAP_GROUP_OBJECT_CLASS"),
            &base.group_object_class,
        ),
        admin_group: text_field(data, "LDAP_ADMIN_GROUP"),
        required_group: text_field(data, "LDAP_REQUIRED_GROUP"),
        tls_ca_cert_file: text_field(data, "LDAP_TLS_CA_CERT_FILE"),
        timeout: wizard_int(data.get("LDAP_TIMEOUT"), 10, Some(1), Some(120)),
        allow_private: false,
    }
}

/// `_ldap_wizard_escape_env_value`: quote values that a shell or .env file would split.
pub fn wizard_escape_env_value(value: &str) -> String {
    if value.contains([' ', '#', '$', '\n']) {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_owned()
    }
}

// ---------------------------------------------------------------- attribute and DN rules

fn attr_ok(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ';')
}

/// `_safe_ldap_attr`: return the attribute name when its characters are safe, else the default.
pub fn safe_ldap_attr(name: &str, default: &str) -> String {
    let candidate = name.trim();
    if candidate.is_empty() {
        return default.to_owned();
    }
    if attr_ok(candidate) {
        candidate.to_owned()
    } else {
        default.to_owned()
    }
}

/// `_validate_dn`: a conservative DN shape (attr=value separated by commas, with escapes).
pub fn validate_dn(dn: &str) -> std::result::Result<String, String> {
    let cleaned = dn.trim().trim_matches(',');
    if cleaned.is_empty() {
        return Ok(String::new());
    }
    if cleaned.len() > 1024 {
        return Err("LDAP DN too long".into());
    }
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0;
    loop {
        let start = i;
        while i < chars.len() && chars[i] != '=' {
            i += 1;
        }
        if i == start || i >= chars.len() || chars[start] == ',' {
            return Err("Invalid LDAP DN".into());
        }
        let attr: String = chars[start..i].iter().collect();
        if !attr_ok(&attr) {
            return Err("Invalid LDAP DN".into());
        }
        i += 1; // '='
        let value_start = i;
        while i < chars.len() && chars[i] != ',' {
            let c = chars[i];
            if c == '\\' {
                i += 1;
                if i >= chars.len() {
                    return Err("Invalid LDAP DN".into());
                }
            } else if matches!(c, '\\' | '+' | '<' | '>' | ';' | '#' | '"' | '=') {
                return Err("Invalid LDAP DN".into());
            }
            i += 1;
        }
        if i == value_start {
            return Err("Invalid LDAP DN".into());
        }
        if i >= chars.len() {
            break;
        }
        i += 1; // ','
        if i >= chars.len() {
            return Err("Invalid LDAP DN".into());
        }
    }
    Ok(cleaned.to_owned())
}

fn join_base(leaf: &str, base: &str) -> std::result::Result<String, String> {
    let leaf = validate_dn(leaf)?;
    let base = validate_dn(base)?;
    Ok(match (leaf.is_empty(), base.is_empty()) {
        (true, _) => base,
        (false, true) => leaf,
        (false, false) => format!("{leaf},{base}"),
    })
}

pub fn user_search_base(cfg: &LdapConfig) -> std::result::Result<String, String> {
    join_base(&cfg.user_dn, &cfg.base_dn)
}

pub fn group_search_base(cfg: &LdapConfig) -> std::result::Result<String, String> {
    join_base(&cfg.group_dn, &cfg.base_dn)
}

/// RFC 4515 filter value escaping, as `ldap3.utils.conv.escape_filter_chars`.
pub fn escape_filter(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\5c"),
            '*' => out.push_str("\\2a"),
            '(' => out.push_str("\\28"),
            ')' => out.push_str("\\29"),
            '\0' => out.push_str("\\00"),
            _ => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------- BER and messages

fn ber_len(len: usize) -> Vec<u8> {
    if len < 128 {
        vec![len as u8]
    } else {
        let bytes: Vec<u8> = {
            let mut n = len;
            let mut b = Vec::new();
            while n > 0 {
                b.push((n & 0xff) as u8);
                n >>= 8;
            }
            b.reverse();
            b
        };
        let mut out = vec![0x80 | bytes.len() as u8];
        out.extend(bytes);
        out
    }
}

fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(ber_len(content.len()));
    out.extend_from_slice(content);
    out
}

fn ber_int(value: i64) -> Vec<u8> {
    let mut bytes: Vec<u8> = {
        let mut n = value;
        let mut b = Vec::new();
        if n == 0 {
            b.push(0);
        }
        while n != 0 {
            b.push((n & 0xff) as u8);
            n >>= 8;
        }
        b.reverse();
        b
    };
    if bytes[0] & 0x80 != 0 {
        bytes.insert(0, 0);
    }
    tlv(0x02, &bytes)
}

fn ber_octet(text: &[u8]) -> Vec<u8> {
    tlv(0x04, text)
}

fn ber_enum(value: u8) -> Vec<u8> {
    tlv(0x0a, &[value])
}

fn ber_bool(value: bool) -> Vec<u8> {
    tlv(0x01, &[if value { 0xff } else { 0x00 }])
}

fn ldap_message(id: i64, op: Vec<u8>) -> Vec<u8> {
    let mut content = ber_int(id);
    content.extend(op);
    tlv(0x30, &content)
}

fn bind_request(name: &str, password: &str) -> Vec<u8> {
    let mut content = ber_int(3);
    content.extend(ber_octet(name.as_bytes()));
    content.extend(tlv(0x80, password.as_bytes()));
    tlv(0x60, &content)
}

fn equality_filter(attr: &str, value: &str) -> Vec<u8> {
    let mut content = ber_octet(attr.as_bytes());
    content.extend(ber_octet(value.as_bytes()));
    tlv(0xa3, &content)
}

fn and_filter(a: Vec<u8>, b: Vec<u8>) -> Vec<u8> {
    let mut content = a;
    content.extend(b);
    tlv(0xa0, &content)
}

fn search_request(base: &str, filter: &[u8], size_limit: i64, attributes: &[&str]) -> Vec<u8> {
    let mut content = ber_octet(base.as_bytes());
    content.extend(ber_enum(2)); // wholeSubtree
    content.extend(ber_enum(0)); // neverDerefAliases
    content.extend(ber_int(size_limit));
    content.extend(ber_int(0)); // no time limit
    content.extend(ber_bool(false));
    content.extend_from_slice(filter);
    let mut attrs = Vec::new();
    for attr in attributes {
        attrs.extend(ber_octet(attr.as_bytes()));
    }
    content.extend(tlv(0x30, &attrs));
    tlv(0x63, &content)
}

fn starttls_request() -> Vec<u8> {
    let name = tlv(0x80, b"1.3.6.1.4.1.1466.20037");
    tlv(0x77, &name)
}

fn unbind_request() -> Vec<u8> {
    tlv(0x42, &[])
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn byte(&mut self) -> std::result::Result<u8, ()> {
        let b = *self.data.get(self.pos).ok_or(())?;
        self.pos += 1;
        Ok(b)
    }

    fn take(&mut self, len: usize) -> std::result::Result<&'a [u8], ()> {
        if self.pos + len > self.data.len() {
            return Err(());
        }
        let out = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(out)
    }

    fn length(&mut self) -> std::result::Result<usize, ()> {
        let first = self.byte()?;
        if first & 0x80 == 0 {
            return Ok(first as usize);
        }
        let count = (first & 0x7f) as usize;
        if count == 0 || count > 4 {
            return Err(());
        }
        let mut len = 0usize;
        for _ in 0..count {
            len = (len << 8) | self.byte()? as usize;
        }
        Ok(len)
    }

    fn tlv(&mut self) -> std::result::Result<(u8, &'a [u8]), ()> {
        let tag = self.byte()?;
        let len = self.length()?;
        Ok((tag, self.take(len)?))
    }

    fn int(&mut self) -> std::result::Result<i64, ()> {
        let (tag, content) = self.tlv()?;
        if tag != 0x02 || content.is_empty() {
            return Err(());
        }
        let mut value = 0i64;
        for byte in content.iter().take(8) {
            value = (value << 8) | *byte as i64;
        }
        Ok(value)
    }

    fn octet(&mut self) -> std::result::Result<String, ()> {
        let (tag, content) = self.tlv()?;
        if tag != 0x04 {
            return Err(());
        }
        Ok(String::from_utf8_lossy(content).into_owned())
    }
}

#[derive(Debug, Clone)]
struct Entry {
    dn: String,
    attrs: Vec<(String, Vec<String>)>,
}

impl Entry {
    fn first(&self, name: &str) -> Option<String> {
        let wanted = name.trim().to_ascii_lowercase();
        self.attrs
            .iter()
            .find(|(key, _)| key.to_ascii_lowercase() == wanted)
            .and_then(|(_, values)| values.first())
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl Stream {
    async fn read_exact(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.read_exact(buf).await.map(|_| ()),
            Stream::Tls(s) => s.read_exact(buf).await.map(|_| ()),
        }
    }

    async fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.write_all(buf).await,
            Stream::Tls(s) => s.write_all(buf).await,
        }
    }

    async fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush().await,
            Stream::Tls(s) => s.flush().await,
        }
    }
}

struct Conn {
    stream: Stream,
    next_id: i64,
    timeout: Duration,
}

#[derive(Debug)]
struct LdapError(String);

impl std::fmt::Display for LdapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn parse_pem_certs(text: &str) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut inside = false;
    let mut body = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("-----BEGIN CERTIFICATE-----") {
            inside = true;
            body.clear();
        } else if trimmed.starts_with("-----END CERTIFICATE-----") {
            if inside && let Ok(bytes) = STANDARD.decode(body.trim()) {
                out.push(bytes);
            }
            inside = false;
        } else if inside {
            body.push_str(trimmed);
        }
    }
    out
}

fn tls_connector(cfg: &LdapConfig) -> std::result::Result<TlsConnector, LdapError> {
    let mut roots = rustls::RootCertStore::empty();
    if cfg.tls_ca_cert_file.trim().is_empty() {
        roots
            .roots
            .extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    } else {
        let text = std::fs::read_to_string(cfg.tls_ca_cert_file.trim()).map_err(|_| {
            LdapError("Could not create LDAP connection: CA certificate file".into())
        })?;
        let certs = parse_pem_certs(&text);
        if certs.is_empty() {
            return Err(LdapError(
                "Could not create LDAP connection: no certificate in CA file".into(),
            ));
        }
        for cert in certs {
            roots
                .add(rustls::pki_types::CertificateDer::from(cert))
                .map_err(|_| {
                    LdapError("Could not create LDAP connection: CA certificate".into())
                })?;
        }
    }
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| LdapError("LDAP TLS setup failed".into()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(config)))
}

async fn wrap_tls(stream: TcpStream, cfg: &LdapConfig) -> std::result::Result<Stream, LdapError> {
    let connector = tls_connector(cfg)?;
    let name = rustls::pki_types::ServerName::try_from(cfg.host.trim().to_owned())
        .map_err(|_| LdapError("LDAP TLS name is not valid".into()))?;
    let tls = connector
        .connect(name, stream)
        .await
        .map_err(|_| LdapError("LDAP TLS handshake failed".into()))?;
    Ok(Stream::Tls(Box::new(tls)))
}

impl Conn {
    async fn open(cfg: &LdapConfig) -> std::result::Result<Conn, LdapError> {
        let timeout = Duration::from_secs(cfg.timeout.clamp(1, 120) as u64);
        let host = cfg.host.trim();
        let resolved =
            tokio::time::timeout(timeout, tokio::net::lookup_host((host, cfg.port as u16)))
                .await
                .map_err(|_| LdapError("LDAP connection failed".into()))?
                .map_err(|_| LdapError("LDAP connection failed".into()))?;
        // The same address guard as core::http: a private address is refused unless the office
        // allows it. We connect to the checked address, so a name cannot change its address
        // between the check and the call.
        let allowed: Vec<std::net::SocketAddr> = resolved
            .filter(|address| cfg.allow_private || !twb_core::http::is_private(address.ip()))
            .collect();
        if allowed.is_empty() {
            return Err(LdapError(
                "LDAP address is inside your own computer or network. The office can allow this in the settings."
                    .into(),
            ));
        }
        let mut tcp = None;
        for address in allowed {
            if let Ok(Ok(stream)) = tokio::time::timeout(timeout, TcpStream::connect(address)).await
            {
                tcp = Some(stream);
                break;
            }
        }
        let tcp = tcp.ok_or_else(|| LdapError("LDAP connection failed".into()))?;
        let stream = if cfg.use_ssl {
            wrap_tls(tcp, cfg).await?
        } else {
            Stream::Plain(tcp)
        };
        Ok(Conn {
            stream,
            next_id: 1,
            timeout,
        })
    }

    async fn read_message(&mut self) -> std::result::Result<(i64, u8, Vec<u8>), LdapError> {
        let read = async {
            let mut tag = [0u8; 1];
            self.stream
                .read_exact(&mut tag)
                .await
                .map_err(|_| LdapError("LDAP connection closed".into()))?;
            if tag[0] != 0x30 {
                return Err(LdapError("LDAP reply was not a message".into()));
            }
            let mut first = [0u8; 1];
            self.stream
                .read_exact(&mut first)
                .await
                .map_err(|_| LdapError("LDAP connection closed".into()))?;
            let len = if first[0] & 0x80 == 0 {
                first[0] as usize
            } else {
                let count = (first[0] & 0x7f) as usize;
                if count == 0 || count > 4 {
                    return Err(LdapError("LDAP reply length is not valid".into()));
                }
                let mut bytes = vec![0u8; count];
                self.stream
                    .read_exact(&mut bytes)
                    .await
                    .map_err(|_| LdapError("LDAP connection closed".into()))?;
                let mut len = 0usize;
                for byte in bytes {
                    len = (len << 8) | byte as usize;
                }
                len
            };
            if len > 4 * 1024 * 1024 {
                return Err(LdapError("LDAP reply is too large".into()));
            }
            let mut content = vec![0u8; len];
            self.stream
                .read_exact(&mut content)
                .await
                .map_err(|_| LdapError("LDAP connection closed".into()))?;
            Ok(content)
        };
        let content = tokio::time::timeout(self.timeout, read)
            .await
            .map_err(|_| LdapError("LDAP timeout".into()))??;
        let mut cursor = Cursor::new(&content);
        let id = cursor
            .int()
            .map_err(|_| LdapError("LDAP reply is not valid".into()))?;
        let (tag, body) = cursor
            .tlv()
            .map_err(|_| LdapError("LDAP reply is not valid".into()))?;
        Ok((id, tag, body.to_vec()))
    }

    async fn send(&mut self, op: Vec<u8>) -> std::result::Result<i64, LdapError> {
        let id = self.next_id;
        self.next_id += 1;
        let bytes = ldap_message(id, op);
        let write = async {
            self.stream
                .write_all(&bytes)
                .await
                .map_err(|_| LdapError("LDAP write failed".into()))?;
            self.stream
                .flush()
                .await
                .map_err(|_| LdapError("LDAP write failed".into()))
        };
        tokio::time::timeout(self.timeout, write)
            .await
            .map_err(|_| LdapError("LDAP timeout".into()))??;
        Ok(id)
    }

    async fn bind(&mut self, name: &str, password: &str) -> std::result::Result<(), LdapError> {
        let id = self.send(bind_request(name, password)).await?;
        loop {
            let (got, tag, body) = self.read_message().await?;
            if got != id {
                continue;
            }
            if tag != 0x61 {
                return Err(LdapError("LDAP bind failed".into()));
            }
            let code = result_code(&body)?;
            if code != 0 {
                return Err(LdapError("LDAP bind failed".into()));
            }
            return Ok(());
        }
    }

    async fn start_tls(&mut self) -> std::result::Result<(), LdapError> {
        let id = self.send(starttls_request()).await?;
        loop {
            let (got, tag, body) = self.read_message().await?;
            if got != id {
                continue;
            }
            if tag != 0x78 {
                return Err(LdapError("LDAP StartTLS failed".into()));
            }
            if result_code(&body)? != 0 {
                return Err(LdapError("LDAP StartTLS failed".into()));
            }
            return Ok(());
        }
    }

    async fn upgrade_tls(self, cfg: &LdapConfig) -> std::result::Result<Conn, LdapError> {
        let Conn {
            stream,
            next_id,
            timeout,
        } = self;
        let stream = match stream {
            Stream::Plain(tcp) => wrap_tls(tcp, cfg).await?,
            Stream::Tls(tls) => Stream::Tls(tls),
        };
        Ok(Conn {
            stream,
            next_id,
            timeout,
        })
    }

    async fn search(
        &mut self,
        base: &str,
        filter: &[u8],
        size_limit: i64,
        attributes: &[&str],
    ) -> std::result::Result<Vec<Entry>, LdapError> {
        let id = self
            .send(search_request(base, filter, size_limit, attributes))
            .await?;
        let mut entries = Vec::new();
        loop {
            let (got, tag, body) = self.read_message().await?;
            if got != id {
                continue;
            }
            match tag {
                0x64 => entries.push(parse_entry(&body)?),
                0x65 => {
                    let code = result_code(&body)?;
                    if code == 0 || code == 4 {
                        return Ok(entries);
                    }
                    return Err(LdapError("LDAP search failed".into()));
                }
                0x73 => continue,
                _ => continue,
            }
        }
    }

    async fn unbind(mut self) {
        let bytes = ldap_message(self.next_id, unbind_request());
        let _ = tokio::time::timeout(self.timeout, self.stream.write_all(&bytes)).await;
    }
}

fn result_code(body: &[u8]) -> std::result::Result<u8, LdapError> {
    let mut cursor = Cursor::new(body);
    let (tag, content) = cursor
        .tlv()
        .map_err(|_| LdapError("LDAP reply is not valid".into()))?;
    if tag != 0x0a || content.is_empty() {
        return Err(LdapError("LDAP reply is not valid".into()));
    }
    Ok(content[0])
}

fn parse_entry(body: &[u8]) -> std::result::Result<Entry, LdapError> {
    let mut cursor = Cursor::new(body);
    let dn = cursor
        .octet()
        .map_err(|_| LdapError("LDAP entry is not valid".into()))?;
    let (tag, attrs_body) = cursor
        .tlv()
        .map_err(|_| LdapError("LDAP entry is not valid".into()))?;
    if tag != 0x30 {
        return Err(LdapError("LDAP entry is not valid".into()));
    }
    let mut attrs_cursor = Cursor::new(attrs_body);
    let mut attrs = Vec::new();
    while attrs_cursor.pos < attrs_cursor.data.len() {
        let (tag, attr_body) = attrs_cursor
            .tlv()
            .map_err(|_| LdapError("LDAP entry is not valid".into()))?;
        if tag != 0x30 {
            return Err(LdapError("LDAP entry is not valid".into()));
        }
        let mut attr_cursor = Cursor::new(attr_body);
        let name = attr_cursor
            .octet()
            .map_err(|_| LdapError("LDAP entry is not valid".into()))?;
        let (values_tag, values_body) = attr_cursor
            .tlv()
            .map_err(|_| LdapError("LDAP entry is not valid".into()))?;
        if values_tag != 0x31 && values_tag != 0x30 {
            return Err(LdapError("LDAP entry is not valid".into()));
        }
        let mut values_cursor = Cursor::new(values_body);
        let mut values = Vec::new();
        while values_cursor.pos < values_cursor.data.len() {
            values.push(
                values_cursor
                    .octet()
                    .map_err(|_| LdapError("LDAP entry is not valid".into()))?,
            );
        }
        attrs.push((name, values));
    }
    Ok(Entry { dn, attrs })
}

async fn service_connection(cfg: &LdapConfig) -> std::result::Result<Conn, LdapError> {
    let mut conn = Conn::open(cfg).await?;
    if cfg.use_tls && !cfg.use_ssl {
        conn.start_tls().await?;
        conn = conn.upgrade_tls(cfg).await?;
    }
    conn.bind(&cfg.bind_dn, &cfg.bind_password).await?;
    Ok(conn)
}

// ---------------------------------------------------------------- the old LDAPService rules

pub struct TestResult {
    pub success: bool,
    pub message: String,
    pub user_count: Option<i64>,
}

/// `_user_dn_member_of_group`: does the group (by CN) list this user DN?
async fn user_dn_member_of_group(
    conn: &mut Conn,
    cfg: &LdapConfig,
    group_cn: &str,
    user_dn: &str,
) -> bool {
    let group_cn = group_cn.trim();
    if group_cn.is_empty() || user_dn.is_empty() {
        return false;
    }
    let Ok(base) = group_search_base(cfg) else {
        return false;
    };
    if base.is_empty() {
        return false;
    }
    let object_class = escape_filter(&safe_ldap_attr(&cfg.group_object_class, "groupOfNames"));
    let cn = escape_filter(group_cn);
    let user = escape_filter(user_dn);
    let filter = and_filter(
        and_filter(
            equality_filter("objectClass", &object_class),
            equality_filter("cn", &cn),
        ),
        equality_filter("member", &user),
    );
    match conn.search(&base, &filter, 1, &["1.1"]).await {
        Ok(entries) => !entries.is_empty(),
        Err(_) => false,
    }
}

pub struct LdapAuth {
    pub username: String,
    pub email: String,
    pub full_name: Option<String>,
    pub is_admin: bool,
}

/// Checks a name and password against LDAP. `None` for every failure, as the old service.
pub async fn authenticate(cfg: &LdapConfig, username: &str, password: &str) -> Option<LdapAuth> {
    let username = username.trim();
    if username.is_empty() || password.is_empty() {
        return None;
    }
    let mut svc = match service_connection(cfg).await {
        Ok(conn) => conn,
        Err(_) => return None,
    };
    let user_base = match user_search_base(cfg) {
        Ok(base) if !base.is_empty() => base,
        _ => {
            svc.unbind().await;
            return None;
        }
    };
    let login_attr = safe_ldap_attr(&cfg.user_login_attr, "uid");
    let email_attr = safe_ldap_attr(&cfg.user_email_attr, "mail");
    let fname_attr = safe_ldap_attr(&cfg.user_fname_attr, "givenName");
    let lname_attr = safe_ldap_attr(&cfg.user_lname_attr, "sn");
    let user_oc = safe_ldap_attr(&cfg.user_object_class, "inetOrgPerson");
    let filter = and_filter(
        equality_filter("objectClass", &escape_filter(&user_oc)),
        equality_filter(
            &escape_filter(&login_attr),
            &escape_filter(&username.to_lowercase()),
        ),
    );
    let mut attrs = vec![
        login_attr.as_str(),
        email_attr.as_str(),
        fname_attr.as_str(),
        lname_attr.as_str(),
    ];
    attrs.sort_unstable();
    attrs.dedup();
    let entries = match svc.search(&user_base, &filter, 2, &attrs).await {
        Ok(entries) => entries,
        Err(_) => {
            svc.unbind().await;
            return None;
        }
    };
    if entries.len() != 1 {
        svc.unbind().await;
        return None;
    }
    let entry = entries[0].clone();
    let user_dn = entry.dn.clone();
    if !cfg.required_group.trim().is_empty()
        && !user_dn_member_of_group(&mut svc, cfg, &cfg.required_group, &user_dn).await
    {
        svc.unbind().await;
        return None;
    }
    svc.unbind().await;

    // Bind as the person to check the password.
    let mut user_conn = match Conn::open(cfg).await {
        Ok(conn) => conn,
        Err(_) => return None,
    };
    if user_conn.bind(&user_dn, password).await.is_err() {
        user_conn.unbind().await;
        return None;
    }
    user_conn.unbind().await;

    let email = entry.first(&email_attr)?.to_lowercase();
    if email.is_empty() {
        return None;
    }
    let first = entry.first(&fname_attr).unwrap_or_default();
    let last = entry.first(&lname_attr).unwrap_or_default();
    let full_name = [first.trim(), last.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let full_name = (!full_name.is_empty()).then_some(full_name);
    let login_name = entry
        .first(&login_attr)
        .map(|value| value.to_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| username.to_lowercase());

    let mut is_admin = false;
    if !cfg.admin_group.trim().is_empty()
        && let Ok(mut check) = service_connection(cfg).await
    {
        is_admin = user_dn_member_of_group(&mut check, cfg, &cfg.admin_group, &user_dn).await;
        check.unbind().await;
    }

    Some(LdapAuth {
        username: login_name,
        email,
        full_name,
        is_admin,
    })
}

/// `_get_or_create_user`: create or update the local account of an LDAP person.
pub fn sync_user(tx: &Tx, auth: &LdapAuth) -> Result<Option<i64>> {
    let email = auth.email.trim().to_lowercase();
    let username = auth.username.trim().to_lowercase();
    let mut user_id: Option<i64> = tx
        .query_row("SELECT id FROM users WHERE email = ?1", [&email], |r| {
            r.get(0)
        })
        .optional()?;
    let now = tx.now();
    let mut changed = false;
    if user_id.is_none() {
        let reserved: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM deleted_usernames WHERE username = ?1)",
            [&username],
            |x| x.get(0),
        )?;
        if reserved {
            return Ok(None);
        }
        let role = if auth.is_admin { "admin" } else { "user" };
        let hours = settings::default_hours(tx);
        tx.execute(
            "INSERT INTO users (username, email, full_name, role, created_at, is_active, auth_provider,
                 standard_hours_per_day)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 'ldap', ?6)",
            rusqlite::params![
                &username,
                &email,
                auth.full_name.as_deref(),
                role,
                now,
                hours
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
             SELECT ?1, id, ?2 FROM roles WHERE name = ?3",
            rusqlite::params![id, now, role],
        )?;
        tx.log(
            Change::created("user", id, &username).describe("LDAP sign-in created the account"),
        )?;
        if tx.registry().events.contains("user.created") {
            tx.event_for(
                "user.created",
                serde_json::json!({"id": id, "username": username, "role": role}),
                &twb_core::Audience::new().user(id).or_can("view_users"),
            )?;
        }
        user_id = Some(id);
    } else if let Some(id) = user_id {
        let (provider, current_username, current_full, current_email, current_role): (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
        ) = tx.query_row(
            "SELECT auth_provider, username, full_name, email, role FROM users WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        let mut next_username = current_username.clone();
        let mut next_full = current_full.clone();
        let mut next_email = current_email.clone();
        let mut next_role = current_role.clone();
        if provider != "ldap" {
            changed = true;
        }
        if !username.is_empty() && current_username != username {
            next_username = username.clone();
            changed = true;
        }
        if auth.full_name.is_some() && current_full != auth.full_name {
            next_full = auth.full_name.clone();
            changed = true;
        }
        if current_email.as_deref() != Some(email.as_str()) {
            next_email = Some(email.clone());
            changed = true;
        }
        if auth.is_admin {
            if current_role != "admin" {
                next_role = "admin".to_owned();
                changed = true;
            }
        } else if current_role == "admin" {
            let lock_out = crate::store::would_lock_out_last_admin(tx, id, true, false)?;
            if !lock_out {
                next_role = "user".to_owned();
                changed = true;
            }
        }
        if changed {
            tx.execute(
                "UPDATE users SET auth_provider = 'ldap', username = ?1, full_name = ?2, email = ?3, role = ?4
                 WHERE id = ?5",
                rusqlite::params![
                    next_username,
                    next_full,
                    next_email,
                    next_role,
                    id
                ],
            )?;
            if auth.is_admin {
                tx.execute(
                    "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
                     SELECT ?1, id, ?2 FROM roles WHERE name = 'admin'",
                    rusqlite::params![id, now],
                )?;
            } else if next_role == "user" && current_role == "admin" {
                tx.execute(
                    "DELETE FROM user_roles WHERE user_id = ?1
                       AND role_id = (SELECT id FROM roles WHERE name = 'admin')",
                    [id],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
                     SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
                    rusqlite::params![id, now],
                )?;
            }
            tx.log(
                Change::updated("user", id, &username).describe("LDAP sign-in updated the account"),
            )?;
            if tx.registry().events.contains("user.updated") {
                tx.event_for(
                    "user.updated",
                    serde_json::json!({"id": id, "username": username, "role": next_role}),
                    &twb_core::Audience::new().user(id).or_can("view_users"),
                )?;
            }
        }
    }
    Ok(user_id)
}

/// `test_connection`: service bind and the count of users under the user subtree.
pub async fn test_connection(cfg: &LdapConfig) -> TestResult {
    let mut conn = match service_connection(cfg).await {
        Ok(conn) => conn,
        Err(error) => {
            return TestResult {
                success: false,
                message: if error.0.contains("LDAP") {
                    error.0
                } else {
                    format!("LDAP error: {}", error.0)
                },
                user_count: None,
            };
        }
    };
    let base = match user_search_base(cfg) {
        Ok(base) => base,
        Err(_) => {
            conn.unbind().await;
            return TestResult {
                success: false,
                message: "Invalid LDAP base DN".into(),
                user_count: None,
            };
        }
    };
    if base.is_empty() {
        conn.unbind().await;
        return TestResult {
            success: false,
            message: "LDAP base DN is required".into(),
            user_count: None,
        };
    }
    let user_oc = safe_ldap_attr(&cfg.user_object_class, "inetOrgPerson");
    let filter = equality_filter("objectClass", &escape_filter(&user_oc));
    match conn.search(&base, &filter, 2001, &["1.1"]).await {
        Ok(entries) => {
            conn.unbind().await;
            let count = entries.len() as i64;
            if count > 2000 {
                TestResult {
                    success: true,
                    message: "Connected; user count exceeds 2000 (showing as 2000+)".into(),
                    user_count: Some(count),
                }
            } else {
                TestResult {
                    success: true,
                    message: "Connected successfully".into(),
                    user_count: Some(count),
                }
            }
        }
        Err(error) => {
            conn.unbind().await;
            TestResult {
                success: false,
                message: if error.0.contains("LDAP") {
                    error.0
                } else {
                    format!("LDAP search failed: {}", error.0)
                },
                user_count: None,
            }
        }
    }
}

/// The read-only summary shown on the admin LDAP settings (old `_ldap_admin_display`).
pub fn admin_display(r: &Reader) -> Result<BTreeMap<String, Value>> {
    let cfg = LdapConfig::from_reader(r)?;
    let method: String = r.setting(settings::AUTH_METHOD)?;
    let enabled = crate::auth_method::ldap_enabled_from_auth_method(Some(&method));
    let mut out = BTreeMap::new();
    out.insert("enabled".into(), Value::Bool(enabled));
    out.insert("host".into(), Value::String(cfg.host));
    out.insert("port".into(), Value::from(cfg.port));
    out.insert("use_ssl".into(), Value::Bool(cfg.use_ssl));
    out.insert("use_tls".into(), Value::Bool(cfg.use_tls));
    out.insert("base_dn".into(), Value::String(cfg.base_dn));
    out.insert("user_dn".into(), Value::String(cfg.user_dn));
    out.insert("login_attr".into(), Value::String(cfg.user_login_attr));
    out.insert(
        "admin_group".into(),
        Value::String(if cfg.admin_group.is_empty() {
            "—".into()
        } else {
            cfg.admin_group
        }),
    );
    out.insert(
        "required_group".into(),
        Value::String(if cfg.required_group.is_empty() {
            "—".into()
        } else {
            cfg.required_group
        }),
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn attribute_names_and_dns_are_checked_conservatively() {
        assert_eq!(safe_ldap_attr("uid", "fallback"), "uid");
        assert_eq!(safe_ldap_attr("objectClass", "fallback"), "objectClass");
        assert_eq!(safe_ldap_attr("bad name", "fallback"), "fallback");
        assert_eq!(safe_ldap_attr("", "fallback"), "fallback");
        assert_eq!(safe_ldap_attr("1bad", "fallback"), "fallback");
        assert_eq!(
            validate_dn(" ou=users,dc=example,dc=com ").unwrap(),
            "ou=users,dc=example,dc=com"
        );
        assert_eq!(validate_dn("").unwrap(), "");
        assert!(validate_dn("not a dn").is_err());
        assert!(validate_dn("cn=ok,dc=example,dc=com,").is_ok());
        assert!(validate_dn(&format!("cn={}", "x".repeat(1100))).is_err());
        assert!(validate_dn("cn=a+cn=b").is_err());
    }

    #[test]
    fn search_bases_join_and_validate() {
        let cfg = LdapConfig::default();
        assert_eq!(
            user_search_base(&cfg).unwrap(),
            "ou=users,dc=example,dc=com"
        );
        assert_eq!(
            group_search_base(&cfg).unwrap(),
            "ou=groups,dc=example,dc=com"
        );
        let only_user = LdapConfig {
            base_dn: String::new(),
            ..LdapConfig::default()
        };
        assert_eq!(user_search_base(&only_user).unwrap(), "ou=users");
        let bad = LdapConfig {
            user_dn: "not a dn".into(),
            ..LdapConfig::default()
        };
        assert!(user_search_base(&bad).is_err());
        assert_eq!(escape_filter("a*(b)\\c"), "a\\2a\\28b\\29\\5cc");
    }

    #[test]
    fn wizard_values_map_like_the_old_helpers() {
        assert!(wizard_truthy(Some(&json!(true))));
        assert!(wizard_truthy(Some(&json!(1))));
        assert!(wizard_truthy(Some(&json!("yes"))));
        assert!(wizard_truthy(Some(&json!("ON"))));
        assert!(!wizard_truthy(Some(&json!("0"))));
        assert!(!wizard_truthy(None));
        assert_eq!(
            wizard_int(Some(&json!("636")), 389, Some(1), Some(65_535)),
            636
        );
        assert_eq!(wizard_int(Some(&json!(0)), 389, Some(1), Some(65_535)), 1);
        assert_eq!(wizard_int(Some(&json!("bad")), 389, None, None), 389);
        let cfg = wizard_cfg_from_json(&json!({
            "LDAP_HOST": "  ldap.example.com ",
            "LDAP_PORT": "636",
            "LDAP_USE_SSL": "true",
            "LDAP_USE_TLS": "0",
            "LDAP_BIND_DN": "cn=reader,dc=example,dc=com",
            "LDAP_BIND_PASSWORD": "s3cret",
            "LDAP_BASE_DN": "dc=example,dc=com",
            "LDAP_USER_LOGIN_ATTR": "",
            "LDAP_TIMEOUT": "500"
        }));
        assert_eq!(cfg.host, "ldap.example.com");
        assert_eq!(cfg.port, 636);
        assert!(cfg.use_ssl);
        assert!(!cfg.use_tls);
        assert_eq!(cfg.user_login_attr, "uid");
        assert_eq!(cfg.timeout, 120);
        assert_eq!(cfg.user_object_class, "inetOrgPerson");
        assert_eq!(wizard_escape_env_value("plain"), "plain");
        assert_eq!(wizard_escape_env_value("a b"), "\"a b\"");
        assert_eq!(wizard_escape_env_value("a\"b c"), "\"a\\\"b c\"");
    }
}
