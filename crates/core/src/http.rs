//! Calls to other programs: time limits, size limit, and no private addresses unless the office allows it
//! (setting `allow_private_addresses`). Tests point all calls to a stand-in server.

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

fn client(guarded: bool) -> Result<reqwest::Client> {
    static CLIENTS: [OnceLock<reqwest::Client>; 2] = [OnceLock::new(), OnceLock::new()];
    let slot = &CLIENTS[guarded as usize];
    if let Some(c) = slot.get() {
        return Ok(c.clone());
    }
    let mut b = reqwest::Client::builder()
        .user_agent("TimeWillBill")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(Policy::custom(move |a| {
            if a.previous().len() > 5 || (guarded && literal_private(a.url())) {
                a.error("redirect refused")
            } else {
                a.follow()
            }
        }));
    if guarded {
        // A proxy from the environment would get around the address check.
        b = b.dns_resolver(std::sync::Arc::new(PublicOnly)).no_proxy();
    }
    let built = b.build().map_err(Error::internal)?;
    Ok(slot.get_or_init(|| built).clone())
}

#[derive(Debug, Clone)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub timeout: Option<Duration>,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Request {
        Request {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: None,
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

async fn send_once(app: &App, request: Request) -> Result<Reply> {
    let stand_in = app.stand_in_url();
    let allow_private =
        stand_in.is_some() || app.read(|r| r.setting("allow_private_addresses")).await?;
    let mut url = check_url(&request.url, allow_private)?;
    if let Some(base) = stand_in {
        let base = Url::parse(&base).map_err(Error::internal)?;
        let _ = url.set_scheme(base.scheme());
        url.set_host(base.host_str()).map_err(Error::internal)?;
        let _ = url.set_port(base.port());
    }
    let unreachable = |e: reqwest::Error| {
        tracing::info!("outside call failed: {}", e.without_url());
        Error::new(
            StatusCode::BAD_GATEWAY,
            "outside_unreachable",
            "The other server could not be reached.",
        )
    };
    let mut b = client(!allow_private)?
        .request(request.method, url)
        .body(request.body);
    for (name, value) in &request.headers {
        b = b.header(name, value);
    }
    if let Some(t) = request.timeout {
        b = b.timeout(t);
    }
    let mut response = b.send().await.map_err(unreachable)?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
        if body.len() + chunk.len() > MAX_REPLY {
            return Err(Error::new(
                StatusCode::BAD_GATEWAY,
                "outside_too_large",
                "The answer of the other server is too large.",
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Reply {
        status,
        headers,
        body,
    })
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
}
