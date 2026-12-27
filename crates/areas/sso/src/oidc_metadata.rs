//! Fetch and cache the OIDC discovery document (`app/utils/oidc_metadata.py`,
//! `app/utils/outbound_url.py`). Rust resolves names and opens TLS itself, so the Python
//! socket/getaddrinfo split stays as two named strategies that use the same resolver.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant as StdInstant};

use serde_json::{Value, json};
use twb_core::App;
use twb_core::http::Request;
use url::{Host, Url};

/// Why an issuer URL cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsafeUrl(pub String);

impl std::fmt::Display for UnsafeUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for UnsafeUrl {}

struct IpCache {
    default_ttl: u64,
    entries: HashMap<String, (String, StdInstant)>,
}

impl IpCache {
    fn new(default_ttl: u64) -> Self {
        Self {
            default_ttl,
            entries: HashMap::new(),
        }
    }

    fn get(&mut self, hostname: &str) -> Option<String> {
        let (ip, expiry) = self.entries.get(hostname)?.clone();
        if StdInstant::now() < expiry {
            Some(ip)
        } else {
            self.entries.remove(hostname);
            None
        }
    }

    fn set(&mut self, hostname: &str, ip: &str, ttl: Option<u64>) {
        let ttl = ttl.unwrap_or(self.default_ttl);
        self.entries.insert(
            hostname.to_owned(),
            (ip.to_owned(), StdInstant::now() + Duration::from_secs(ttl)),
        );
    }

    fn clear(&mut self, hostname: Option<&str>) {
        match hostname {
            Some(host) => {
                self.entries.remove(host);
            }
            None => self.entries.clear(),
        }
    }
}

/// Mask an IP address for logs: show only the first part of an IPv4 address.
pub fn mask_ip(ip: &str) -> String {
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() == 4 {
        format!("{}.xxx.xxx.xxx", parts[0])
    } else {
        ip.to_owned()
    }
}

fn cache() -> &'static Mutex<IpCache> {
    static CACHE: OnceLock<Mutex<IpCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(IpCache::new(300)))
}

/// Start the name cache with a new default TTL.
pub fn initialize_ip_cache(ttl: u64) {
    let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
    *cache = IpCache::new(ttl);
}

pub fn cache_get(hostname: &str) -> Option<String> {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(hostname)
}

pub fn cache_set(hostname: &str, ip: &str, ttl: Option<u64>) {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set(hostname, ip, ttl);
}

pub fn cache_clear(hostname: Option<&str>) {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear(hostname);
}

fn host_text(url: &Url) -> String {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.to_string(),
        Some(Host::Ipv6(ip)) => ip.to_string(),
        Some(Host::Domain(name)) => name.to_string(),
        None => String::new(),
    }
}

fn is_metadata_host(host: &str) -> bool {
    matches!(
        host.trim_end_matches('.').to_ascii_lowercase().as_str(),
        "metadata" | "metadata.google.internal" | "kubernetes.default"
    )
}

fn is_loopback_host(host: &str) -> bool {
    matches!(
        host.trim_matches(['[', ']']).to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    )
}

/// Validate an OIDC issuer URL for the discovery fetch.
///
/// - https is always allowed
/// - http is allowed only for localhost / 127.0.0.1 / ::1
/// - private / link-local addresses are allowed (enterprise identity providers)
/// - metadata host names remain blocked
pub fn validate_oidc_issuer_url(url: Option<&str>) -> Result<String, UnsafeUrl> {
    let candidate = url
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| UnsafeUrl("Issuer URL is required".into()))?;
    let mut parsed =
        Url::parse(candidate).map_err(|error| UnsafeUrl(format!("Invalid URL: {error}")))?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(UnsafeUrl(
            "Issuer URL scheme must be https (or http for localhost)".into(),
        ));
    }
    let host = host_text(&parsed);
    if host.is_empty() {
        return Err(UnsafeUrl("Issuer URL must include a hostname".into()));
    }
    if is_metadata_host(&host) {
        return Err(UnsafeUrl("Issuer host is not allowed".into()));
    }
    if scheme == "http" && !is_loopback_host(&host) {
        return Err(UnsafeUrl(
            "http issuer URLs are only allowed for localhost".into(),
        ));
    }
    parsed.set_fragment(None);
    Ok(parsed.to_string())
}

fn resolve_with(hostname: &str, timeout: u64) -> Result<String, String> {
    use std::net::ToSocketAddrs;
    let _ = timeout;
    let mut found = (hostname, 0u16)
        .to_socket_addrs()
        .map_err(|error| error.to_string())?;
    found
        .next()
        .map(|address| address.ip().to_string())
        .ok_or_else(|| "No address found".to_owned())
}

/// Resolve a host name through the socket strategy (first address of the first family).
pub fn resolve_hostname_socket(
    hostname: &str,
    timeout: u64,
) -> (bool, Option<String>, Option<String>) {
    match resolve_with(hostname, timeout) {
        Ok(ip) if ip.parse::<IpAddr>().is_ok() => (true, Some(ip), None),
        Ok(_) => (false, None, Some("No address found".into())),
        Err(error) => (
            false,
            None,
            Some(format!("Socket DNS resolution failed: {error}")),
        ),
    }
}

/// Resolve a host name through the getaddrinfo strategy.
pub fn resolve_hostname_getaddrinfo(
    hostname: &str,
    timeout: u64,
) -> (bool, Option<String>, Option<String>) {
    match resolve_with(hostname, timeout) {
        Ok(ip) if ip.parse::<IpAddr>().is_ok() => (true, Some(ip), None),
        Ok(_) => (false, None, Some("No address found".into())),
        Err(error) => (
            false,
            None,
            Some(format!("getaddrinfo DNS resolution failed: {error}")),
        ),
    }
}

/// Resolve a host name using the configured strategy.
pub fn resolve_hostname_multiple_strategies(
    hostname: &str,
    timeout: u64,
    strategy: &str,
    use_cache: bool,
) -> (bool, Option<String>, Option<String>, String) {
    if twb_core::http::outside_blocked() {
        return (
            false,
            None,
            Some("Calls to other programs are switched off in this copy of the program.".into()),
            "none".to_owned(),
        );
    }
    if use_cache && let Some(ip) = cache_get(hostname) {
        return (true, Some(ip), None, "cache".into());
    }
    type Resolver = fn(&str, u64) -> (bool, Option<String>, Option<String>);
    let strategies: Vec<(&str, Resolver)> = match strategy.trim().to_ascii_lowercase().as_str() {
        "auto" | "both" => vec![
            ("socket", resolve_hostname_socket),
            ("getaddrinfo", resolve_hostname_getaddrinfo),
        ],
        "getaddrinfo" => vec![("getaddrinfo", resolve_hostname_getaddrinfo)],
        _ => vec![("socket", resolve_hostname_socket)],
    };
    let mut last_error = None;
    for (name, resolver) in strategies {
        let (ok, ip, error) = resolver(hostname, timeout);
        if ok && let Some(ip) = ip {
            if use_cache {
                cache_set(hostname, &ip, None);
            }
            return (true, Some(ip), None, name.to_owned());
        }
        last_error = error;
    }
    (
        false,
        None,
        Some(last_error.unwrap_or_else(|| "All resolution strategies failed".into())),
        "none".to_owned(),
    )
}

/// Test DNS resolution for a host name using the configured strategy.
pub fn test_dns_resolution(
    hostname: &str,
    timeout: u64,
    strategy: &str,
) -> (bool, Option<String>, Option<String>, String) {
    resolve_hostname_multiple_strategies(hostname, timeout, strategy, true)
}

/// Settings of one discovery fetch.
#[derive(Debug, Clone)]
pub struct FetchParams {
    pub max_retries: u64,
    pub retry_delay: u64,
    pub timeout: u64,
    pub use_dns_test: bool,
    pub dns_strategy: String,
    pub use_ip_directly: bool,
    pub use_docker_internal: bool,
}

impl Default for FetchParams {
    fn default() -> Self {
        Self {
            max_retries: 3,
            retry_delay: 2,
            timeout: 10,
            use_dns_test: true,
            dns_strategy: "auto".into(),
            use_ip_directly: true,
            use_docker_internal: true,
        }
    }
}

/// Fetch the OIDC discovery document with the old diagnostics shape.
pub async fn fetch_oidc_metadata(
    app: &App,
    issuer_url: &str,
    params: &FetchParams,
) -> (Option<Value>, Option<String>, Value) {
    let mut diagnostics = json!({
        "dns_resolution": {},
        "strategies_tried": [],
        "connection_pool_stats": {},
    });
    let Ok(safe_issuer) = validate_oidc_issuer_url(Some(issuer_url)) else {
        return (
            None,
            Some("Invalid or disallowed issuer URL".into()),
            diagnostics,
        );
    };
    let Ok(parsed) = Url::parse(&safe_issuer) else {
        return (None, Some("Failed to parse issuer URL".into()), diagnostics);
    };
    let hostname = host_text(&parsed);
    let mut dns_strategy_used = "none".to_owned();
    if params.use_dns_test {
        let (ok, ip, error, used) = resolve_hostname_multiple_strategies(
            &hostname,
            params.timeout,
            &params.dns_strategy,
            true,
        );
        dns_strategy_used = used.clone();
        diagnostics["dns_resolution"] = json!({
            "success": ok,
            "ip_address": ip.as_deref().map(mask_ip),
            "strategy": used,
            "error": error,
        });
    }
    let fetch_url = format!(
        "{}/.well-known/openid-configuration",
        safe_issuer.trim_end_matches('/')
    );
    let attempts = params.max_retries.max(1);
    let mut last_error = None;
    let mut tried = Vec::new();
    for attempt in 1..=attempts {
        tried.push(json!({
            "attempt": attempt,
            "url": fetch_url,
            "strategy": dns_strategy_used,
        }));
        diagnostics["strategies_tried"] = json!(tried.clone());
        let mut request = Request::get(&fetch_url).header("accept", "application/json");
        request.timeout = Some(Duration::from_secs(params.timeout.max(1)));
        match app.send(request).await {
            Ok(reply) if reply.ok() => match reply.json::<Value>() {
                Ok(value) if value.is_object() => {
                    if let (Some(expected), Some(got)) = (
                        Some(issuer_url.trim().trim_end_matches('/')),
                        value
                            .get("issuer")
                            .and_then(Value::as_str)
                            .map(|s| s.trim_end_matches('/')),
                    ) {
                        if expected != got && !expected.is_empty() {
                            last_error =
                                Some("Discovery issuer does not match OIDC_ISSUER".to_owned());
                        } else {
                            return (Some(value), None, diagnostics);
                        }
                    } else {
                        return (Some(value), None, diagnostics);
                    }
                }
                Ok(_) => last_error = Some("Invalid metadata document".to_owned()),
                Err(_) => last_error = Some("Invalid metadata document".to_owned()),
            },
            Ok(reply) => last_error = Some(format!("HTTP {}", reply.status)),
            Err(error) => {
                last_error = Some(if error.message.is_empty() {
                    "Could not fetch provider metadata".to_owned()
                } else {
                    error.message.clone()
                });
            }
        }
        if attempt < attempts && params.retry_delay > 0 {
            tokio::time::sleep(Duration::from_secs(params.retry_delay)).await;
        }
    }
    (
        None,
        Some(last_error.unwrap_or_else(|| "Could not fetch provider metadata".into())),
        diagnostics,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issuer_url_rules_follow_the_old_program() {
        assert!(validate_oidc_issuer_url(Some("https://auth.example.test")).is_ok());
        assert!(validate_oidc_issuer_url(Some("http://localhost:8080")).is_ok());
        assert!(validate_oidc_issuer_url(Some("http://127.0.0.1:8080")).is_ok());
        assert!(validate_oidc_issuer_url(Some("http://[::1]:8080")).is_ok());
        assert!(validate_oidc_issuer_url(Some("http://auth.example.test")).is_err());
        assert!(validate_oidc_issuer_url(Some("ftp://auth.example.test")).is_err());
        assert!(validate_oidc_issuer_url(Some("https://metadata.google.internal")).is_err());
        assert!(validate_oidc_issuer_url(Some("https://kubernetes.default")).is_err());
        assert!(validate_oidc_issuer_url(Some("")).is_err());
        assert!(validate_oidc_issuer_url(None).is_err());
    }

    #[test]
    fn ip_cache_get_set_clear_and_mask() {
        initialize_ip_cache(300);
        cache_clear(None);
        cache_set("auth.example.test", "203.0.113.9", Some(60));
        assert_eq!(
            cache_get("auth.example.test").as_deref(),
            Some("203.0.113.9")
        );
        cache_clear(Some("auth.example.test"));
        assert!(cache_get("auth.example.test").is_none());
        assert_eq!(mask_ip("203.0.113.9"), "203.xxx.xxx.xxx");
        assert_eq!(mask_ip("2001:db8::1"), "2001:db8::1");
        let mut cache = IpCache::new(60);
        cache.set("h", "192.0.2.1", None);
        assert_eq!(cache.get("h").as_deref(), Some("192.0.2.1"));
        cache.clear(None);
        assert!(cache.get("h").is_none());
    }

    #[test]
    fn name_resolution_strategies_agree() {
        for strategy in ["auto", "both", "socket", "getaddrinfo"] {
            let (ok, ip, error, used) =
                resolve_hostname_multiple_strategies("localhost", 2, strategy, false);
            assert!(ok, "{strategy}: {error:?}");
            assert!(ip.is_some());
            assert_ne!(used, "none");
        }
        let (ok, _, _, used) = test_dns_resolution("localhost", 2, "socket");
        assert!(ok);
        assert_eq!(used, "socket");
        let (ok, ip, err) = resolve_hostname_socket("localhost", 2);
        assert!(ok && ip.is_some() && err.is_none());
        let (ok, ip, err) = resolve_hostname_getaddrinfo("localhost", 2);
        assert!(ok && ip.is_some() && err.is_none());
    }
}
