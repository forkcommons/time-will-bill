//! Calls to other programs: time limits, size limit, redirects per call, and no private addresses
//! unless the office allows it (setting `allow_private_addresses`). Tests point all calls to a
//! stand-in server.
//!
//! Redirects are followed here, one step at a time, so that every step goes through the same
//! address guard and a step to another host, another port or to `http` loses the sign-in headers,
//! the cookies and the body.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;

use axum::http::StatusCode;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
pub use reqwest::{Method, Url};
use serde::Serialize;

use crate::app::App;
use crate::error::{Error, Result};

const MAX_REPLY: usize = 20 * 1024 * 1024;
/// Redirects followed when the caller does not choose.
const DEFAULT_REDIRECTS: u32 = 5;

fn private_v4(a: Ipv4Addr) -> bool {
    let [x, y, z, _] = a.octets();
    a.is_private()
        || a.is_loopback()
        || a.is_link_local()
        || a.is_broadcast()
        || a.is_multicast()
        || a.is_documentation()
        || x == 0
        || x >= 240
        || (x == 100 && (64..128).contains(&y))
        || (x == 192 && y == 0 && z == 0)
        || (x == 198 && (y == 18 || y == 19))
}

/// Addresses inside this computer or this network.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => private_v4(a),
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return private_v4(v4);
            }
            let s = a.segments();
            // NAT64 and 6to4 carry an IPv4 address inside.
            let inside = |h: u16, l: u16| Ipv4Addr::from(((h as u32) << 16) | l as u32);
            a == Ipv6Addr::LOCALHOST
                || a.is_unspecified()
                || a.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] == 0x2001 && s[1] == 0x0db8)
                || (s[0] == 0x2001 && s[1] == 0)
                || (s[0] == 0x0064 && s[1] == 0xff9b && private_v4(inside(s[6], s[7])))
                || (s[0] == 0x2002 && private_v4(inside(s[1], s[2])))
                || s[..6] == [0, 0, 0, 0, 0, 0]
        }
    }
}

/// Resolves a name at connect time and keeps only public addresses. A name that changes its
/// address between the check and the call is resolved again here for every step.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            let allowed: Vec<SocketAddr> =
                found.into_iter().filter(|a| !is_private(a.ip())).collect();
            if allowed.is_empty() {
                return Err("this address is private".into());
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

fn literal_private(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(a)) => is_private(a.into()),
        Some(url::Host::Ipv6(a)) => is_private(a.into()),
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
        None => true,
    }
}

/// An address the office typed (a webhook, a server): http or https, and not private unless allowed.
pub fn check_url(text: &str, allow_private: bool) -> Result<Url> {
    let url = Url::parse(text)
        .map_err(|_| Error::field("url", "Enter a whole address, like https://example.com/x."))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::field(
            "url",
            "The address must start with https:// or http://.",
        ));
    }
    if !allow_private && literal_private(&url) {
        return Err(private_error());
    }
    Ok(url)
}

fn private_error() -> Error {
    Error::new(
        StatusCode::BAD_REQUEST,
        "private_address",
        "This address is inside your own computer or network. The office can allow this in the settings.",
    )
}

fn bad_redirect() -> Error {
    Error::new(
        StatusCode::BAD_GATEWAY,
        "outside_bad_redirect",
        "The other server sent a redirect to an address that is not allowed.",
    )
}

/// What a call does when the other server answers with a redirect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redirects {
    /// Do not follow: the 3xx reply comes back to the caller.
    None,
    /// Follow at most this many redirects. A further redirect comes back as a 3xx reply.
    AtMost(u32),
}

impl Default for Redirects {
    fn default() -> Self {
        Redirects::AtMost(DEFAULT_REDIRECTS)
    }
}

/// A client certificate for a call (mutual TLS): the PEM certificate and the PEM private key.
/// The key file or value is kept sealed in the settings; it is only opened for the call.
#[derive(Clone)]
pub struct ClientCertificate {
    cert_pem: Vec<u8>,
    key_pem: Vec<u8>,
}

impl std::fmt::Debug for ClientCertificate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClientCertificate(<hidden>)")
    }
}

impl ClientCertificate {
    pub fn from_pem(cert_pem: impl Into<Vec<u8>>, key_pem: impl Into<Vec<u8>>) -> Self {
        ClientCertificate {
            cert_pem: cert_pem.into(),
            key_pem: key_pem.into(),
        }
    }

    /// Reads the certificate and key files. `None` when either path is empty or is not a file, as
    /// the old program then sent without a client certificate.
    pub fn from_files(cert_path: &str, key_path: &str) -> Result<Option<ClientCertificate>> {
        let (cert_path, key_path) = (cert_path.trim(), key_path.trim());
        if cert_path.is_empty() || key_path.is_empty() {
            return Ok(None);
        }
        let cert = std::path::Path::new(cert_path);
        let key = std::path::Path::new(key_path);
        if !cert.is_file() || !key.is_file() {
            return Ok(None);
        }
        let cert_pem = std::fs::read(cert).map_err(|_| {
            Error::field(
                "peppol_native_cert_path",
                "The certificate file cannot be read.",
            )
        })?;
        let key_pem = std::fs::read(key)
            .map_err(|_| Error::field("peppol_native_key_path", "The key file cannot be read."))?;
        Ok(Some(ClientCertificate { cert_pem, key_pem }))
    }

    fn identity(&self) -> Result<reqwest::Identity> {
        let mut pem = self.cert_pem.clone();
        if !pem.ends_with(b"\n") {
            pem.push(b'\n');
        }
        pem.extend_from_slice(&self.key_pem);
        reqwest::Identity::from_pem(&pem).map_err(|_| {
            Error::new(
                StatusCode::BAD_REQUEST,
                "bad_certificate",
                "The client certificate and its key cannot be used together.",
            )
        })
    }
}

fn client_builder(guarded: bool) -> reqwest::ClientBuilder {
    let b = reqwest::Client::builder()
        .user_agent("TimeWillBill")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        // Redirects are followed by `send_once`, one checked step at a time.
        .redirect(Policy::none());
    if guarded {
        // A proxy from the environment would get around the address check. The resolver checks
        // again at every connect, so a name that changes its address cannot get in.
        b.dns_resolver(std::sync::Arc::new(PublicOnly)).no_proxy()
    } else {
        b
    }
}

fn client(guarded: bool, cert: Option<&ClientCertificate>) -> Result<reqwest::Client> {
    if let Some(cert) = cert {
        return client_builder(guarded)
            .identity(cert.identity()?)
            .build()
            .map_err(Error::internal);
    }
    static CLIENTS: [OnceLock<reqwest::Client>; 2] = [OnceLock::new(), OnceLock::new()];
    let slot = &CLIENTS[guarded as usize];
    if let Some(c) = slot.get() {
        return Ok(c.clone());
    }
    let built = client_builder(guarded).build().map_err(Error::internal)?;
    Ok(slot.get_or_init(|| built).clone())
}

#[derive(Debug, Clone)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub timeout: Option<Duration>,
    pub redirects: Redirects,
    /// Largest reply accepted, in bytes. `None`: 20 MB.
    pub max_reply: Option<usize>,
    /// A client certificate for this call.
    pub client_certificate: Option<ClientCertificate>,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Request {
        Request {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: None,
            redirects: Redirects::default(),
            max_reply: None,
            client_certificate: None,
        }
    }

    pub fn get(url: impl Into<String>) -> Request {
        Request::new(Method::GET, url)
    }

    pub fn post(url: impl Into<String>) -> Request {
        Request::new(Method::POST, url)
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Request {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, content_type: &str, body: impl Into<Vec<u8>>) -> Request {
        self.body = body.into();
        self.header("content-type", content_type)
    }

    pub fn json(self, value: &impl Serialize) -> Result<Request> {
        let body = serde_json::to_vec(value)?;
        Ok(self.body("application/json", body))
    }

    /// Choose how many redirects this call follows.
    pub fn redirects(mut self, redirects: Redirects) -> Request {
        self.redirects = redirects;
        self
    }

    /// Largest reply accepted for this call, in bytes.
    pub fn max_reply(mut self, bytes: usize) -> Request {
        self.max_reply = Some(bytes);
        self
    }

    /// Use a client certificate for this call.
    pub fn client_certificate(mut self, certificate: ClientCertificate) -> Request {
        self.client_certificate = Some(certificate);
        self
    }
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|_| {
            Error::new(
                StatusCode::BAD_GATEWAY,
                "outside_bad_reply",
                "The other server sent an answer that cannot be read.",
            )
        })
    }
}

/// The host name of an address, without its port, for the outside call hook.
fn host_of(url: &str) -> String {
    Url::parse(url.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Sends a request. Use `app.send(..)`.
pub(crate) async fn send(app: &App, request: Request) -> Result<Reply> {
    let hook = app.registry().hooks.as_ref().and_then(|h| h.outside_call);
    let host = if hook.is_some() {
        host_of(&request.url)
    } else {
        String::new()
    };
    let started = hook.map(|_| std::time::Instant::now());
    let result = send_once(app, request).await;
    if let Some(hook) = hook {
        let (outcome, status) = match &result {
            // As the old integration helper `session_request`: only a status of 500 or more is
            // an HTTP error.
            Ok(reply) if reply.status < 500 => ("ok", Some(reply.status)),
            Ok(reply) => ("http_error", Some(reply.status)),
            Err(_) => ("error", None),
        };
        let call = crate::hooks::OutsideCall {
            host,
            outcome,
            status,
            duration_seconds: started.map_or(0.0, |s| s.elapsed().as_secs_f64()),
        };
        let app_for_hook = app.clone();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hook(&app_for_hook, call))) {
            Ok(fut) => app.spawn_hook("outside call", fut),
            Err(_) => tracing::warn!("outside call hook failed"),
        }
    }
    result
}

/// Which part of an address decides "another server": its scheme, its host or its port.
fn origin(url: &Url) -> (String, String, u16) {
    let scheme = url.scheme().to_ascii_lowercase();
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let port = url
        .port_or_known_default()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    (scheme, host, port)
}

/// Headers that carry a sign-in or a cookie. They never go on to another server or over plain http.
fn is_sign_in_header(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "x-api-key"
            | "api-key"
            | "x-sentry-auth"
    )
}

fn is_body_header(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "content-type" | "content-length"
    )
}

/// Changes the method, the headers and the body for the next step of a redirect. After a step to
/// another host, another port or to http, the sign-in headers, the cookies and the body do not go.
fn prepare_redirect(
    status: u16,
    from: &Url,
    to: &Url,
    method: &mut Method,
    headers: &mut Vec<(String, String)>,
    body: &mut Vec<u8>,
) {
    let same = origin(from) == origin(to);
    if !same {
        headers.retain(|(name, _)| !is_sign_in_header(name));
    }
    let drop_body =
        !same || status == 303 || (matches!(status, 301 | 302) && *method == Method::POST);
    if drop_body {
        body.clear();
        headers.retain(|(name, _)| !is_body_header(name));
        if *method != Method::GET && *method != Method::HEAD {
            *method = Method::GET;
        }
    }
}

/// The next address of a redirect, after the whole address guard. Relative addresses follow the
/// current one.
fn redirect_target(current: &Url, location: &str, allow_private: bool) -> Result<Url> {
    let joined = current.join(location.trim()).map_err(|_| bad_redirect())?;
    if !matches!(joined.scheme(), "http" | "https") {
        return Err(bad_redirect());
    }
    check_url(joined.as_str(), allow_private).map_err(|e| {
        if e.code == "private_address" {
            private_error()
        } else {
            bad_redirect()
        }
    })
}

/// A stand-in server in tests plays every other program: the address keeps its path and query but
/// goes to the stand-in host and port.
fn stand_in_target(url: &Url, base: Option<&str>) -> Result<Url> {
    let Some(base) = base else {
        return Ok(url.clone());
    };
    let base = Url::parse(base).map_err(Error::internal)?;
    let mut out = url.clone();
    let _ = out.set_scheme(base.scheme());
    out.set_host(base.host_str()).map_err(Error::internal)?;
    let _ = out.set_port(base.port());
    Ok(out)
}

fn error_chain(e: &reqwest::Error) -> String {
    let mut text = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

async fn send_once(app: &App, request: Request) -> Result<Reply> {
    let stand_in = app.stand_in_url();
    let allow_private =
        stand_in.is_some() || app.read(|r| r.setting("allow_private_addresses")).await?;
    let guarded = !allow_private;
    let limit = request.max_reply.unwrap_or(MAX_REPLY);
    let unreachable = |e: reqwest::Error| {
        let detail = error_chain(&e);
        if detail.contains("this address is private") {
            return private_error();
        }
        tracing::info!("outside call failed: {}", detail);
        Error::new(
            StatusCode::BAD_GATEWAY,
            "outside_unreachable",
            "The other server could not be reached.",
        )
    };
    let too_large = || {
        Error::new(
            StatusCode::BAD_GATEWAY,
            "outside_too_large",
            "The answer of the other server is too large.",
        )
    };
    let mut current = check_url(&request.url, allow_private)?;
    let mut method = request.method.clone();
    let mut headers = request.headers.clone();
    let mut body = request.body.clone();
    let (follow, mut hops_left) = match request.redirects {
        Redirects::None => (false, 0),
        Redirects::AtMost(n) => (true, n),
    };
    loop {
        let target = stand_in_target(&current, stand_in.as_deref())?;
        let client = client(guarded, request.client_certificate.as_ref())?;
        let mut b = client.request(method.clone(), target).body(body.clone());
        for (name, value) in &headers {
            b = b.header(name, value);
        }
        if let Some(t) = request.timeout {
            b = b.timeout(t);
        }
        let mut response = b.send().await.map_err(&unreachable)?;
        let status = response.status().as_u16();
        let reply_headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    String::from_utf8_lossy(v.as_bytes()).into_owned(),
                )
            })
            .collect();
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned);
        if follow
            && hops_left > 0
            && matches!(status, 301 | 302 | 303 | 307 | 308)
            && let Some(location) = location
        {
            let next = redirect_target(&current, &location, allow_private)?;
            prepare_redirect(
                status,
                &current,
                &next,
                &mut method,
                &mut headers,
                &mut body,
            );
            hops_left -= 1;
            current = next;
            continue;
        }
        let mut out = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(&unreachable)? {
            if out.len().saturating_add(chunk.len()) > limit {
                return Err(too_large());
            }
            out.extend_from_slice(&chunk);
        }
        return Ok(Reply {
            status,
            headers: reply_headers,
            body: out,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_are_refused() {
        for url in [
            "http://127.0.0.1/",
            "http://localhost/",
            "http://a.localhost/",
            "http://10.1.2.3/",
            "http://192.168.0.1:8080/",
            "http://169.254.169.254/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://2130706433/",
            "http://0.0.0.0/",
            "http://[fd00::1]/",
            "http://100.64.0.1/",
        ] {
            assert!(check_url(url, false).is_err(), "{url}");
            assert!(check_url(url, true).is_ok(), "{url}");
        }
        assert!(check_url("https://example.com/hook", false).is_ok());
        assert!(check_url("file:///etc/passwd", true).is_err());
        assert!(check_url("example.com", true).is_err());
        assert!(!is_private("93.184.216.34".parse().unwrap()));
    }

    #[test]
    fn a_redirect_to_another_host_port_or_http_drops_sign_in_headers_cookies_and_body() {
        let https = |host: &str, port: u16| {
            Url::parse(&format!("https://{host}:{port}/start")).expect("url")
        };
        let start = https("a.example.test", 8443);
        let cases = [
            ("another host", https("b.example.test", 8443)),
            ("another port", https("a.example.test", 9443)),
            (
                "http",
                Url::parse("http://a.example.test:8443/start").expect("url"),
            ),
        ];
        for (name, next) in cases {
            let mut method = Method::POST;
            let mut headers = vec![
                ("Authorization".to_owned(), "Bearer secret".to_owned()),
                ("Cookie".to_owned(), "session=abc".to_owned()),
                ("Content-Type".to_owned(), "text/plain".to_owned()),
                ("Accept".to_owned(), "application/json".to_owned()),
            ];
            let mut body = b"private text".to_vec();
            prepare_redirect(307, &start, &next, &mut method, &mut headers, &mut body);
            assert_eq!(method, Method::GET, "{name}");
            assert!(body.is_empty(), "{name}");
            assert!(
                headers
                    .iter()
                    .all(|(h, _)| !is_sign_in_header(h) && !is_body_header(h)),
                "{name}: {headers:?}"
            );
            assert!(
                headers.iter().any(|(h, _)| h == "Accept"),
                "{name}: other headers stay"
            );
        }
        // Same server, same scheme and port: the body and the sign-in stay on a 307.
        let same = Url::parse("https://a.example.test:8443/other").expect("url");
        let mut method = Method::POST;
        let mut headers = vec![
            ("Authorization".to_owned(), "Bearer secret".to_owned()),
            ("Cookie".to_owned(), "session=abc".to_owned()),
            ("Content-Type".to_owned(), "text/plain".to_owned()),
        ];
        let mut body = b"private text".to_vec();
        prepare_redirect(307, &start, &same, &mut method, &mut headers, &mut body);
        assert_eq!(method, Method::POST);
        assert_eq!(body, b"private text");
        assert_eq!(headers.len(), 3);
    }

    #[test]
    fn each_redirect_step_goes_through_the_address_guard() {
        let from = Url::parse("https://example.test/a").expect("url");
        assert_eq!(
            redirect_target(&from, "/next", false)
                .expect("same server")
                .as_str(),
            "https://example.test/next"
        );
        let refused = redirect_target(&from, "http://127.0.0.1/x", false).unwrap_err();
        assert_eq!(refused.code, "private_address");
        assert!(redirect_target(&from, "http://10.0.0.5/x", false).is_err());
        assert!(redirect_target(&from, "http://127.0.0.1/x", true).is_ok());
        assert!(redirect_target(&from, "ftp://example.test/x", false).is_err());
    }

    #[tokio::test]
    async fn the_address_guard_refuses_a_name_that_resolves_to_a_private_address() {
        let name: Name = "localhost".parse().expect("name");
        assert!(PublicOnly.resolve(name).await.is_err());
    }
}
