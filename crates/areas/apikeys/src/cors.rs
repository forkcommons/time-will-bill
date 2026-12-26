//! CORS allowlist and preflight headers for `/api/v1`, as `app/utils/cors.py`.
//! Never `*`: only listed origins and the same host are allowed.

use twb_core::http::Url;

/// `_origin_from_base_url`: `scheme://host[:port]` of a full web address.
pub fn origin_from_base_url(base_url: &str) -> Option<String> {
    let url = Url::parse(base_url.trim()).ok()?;
    if url.scheme().is_empty() || url.host_str().is_none() {
        return None;
    }
    Some(
        url.origin()
            .ascii_serialization()
            .trim_end_matches('/')
            .to_owned(),
    )
}

fn add(all: &mut Vec<String>, origin: Option<String>) {
    let Some(text) = origin else { return };
    let cleaned = text.trim().trim_end_matches('/').to_owned();
    if cleaned.is_empty() || cleaned == "*" {
        return;
    }
    if !all.iter().any(|o| o.eq_ignore_ascii_case(&cleaned)) {
        all.push(cleaned);
    }
}

/// `get_cors_allowed_origins`: the explicit list plus the origin of the web address of the office.
pub fn allowed_origins(setting: &str, base_url: &str) -> Vec<String> {
    let mut all = Vec::new();
    for origin in setting.split(',') {
        add(&mut all, Some(origin.to_owned()));
    }
    add(&mut all, origin_from_base_url(base_url));
    all
}

fn same_host(origin: &str, hosts: &[String]) -> bool {
    let candidate = origin.trim().trim_end_matches('/').to_ascii_lowercase();
    !candidate.is_empty()
        && candidate != "*"
        && hosts
            .iter()
            .any(|host| host.trim_end_matches('/').eq_ignore_ascii_case(&candidate))
}

/// `cors_origin_allowed`: true for a listed origin or the host of this request.
pub fn origin_allowed(
    origin: Option<&str>,
    allowed: &[String],
    scheme: &str,
    host: &str,
    forwarded_proto: Option<&str>,
    forwarded_host: Option<&str>,
) -> bool {
    let Some(origin) = origin.map(str::trim).filter(|o| !o.is_empty() && *o != "*") else {
        return false;
    };
    if allowed.iter().any(|o| {
        o.trim_end_matches('/')
            .eq_ignore_ascii_case(origin.trim_end_matches('/'))
    }) {
        return true;
    }
    let mut hosts = vec![format!("{scheme}://{host}")];
    if let Some(proto) = forwarded_proto.and_then(|p| p.split(',').next())
        && let Some(name) = forwarded_host.and_then(|h| h.split(',').next())
    {
        let proto = proto.trim();
        let name = name.trim();
        if !proto.is_empty() && !name.is_empty() {
            hosts.push(format!("{proto}://{name}"));
        }
    }
    same_host(origin, &hosts)
}

/// The headers of the old `OPTIONS /api/v1/*` answer when the origin is allowed. `None`: not allowed.
pub fn preflight(
    origin: Option<&str>,
    allowed: &[String],
    scheme: &str,
    host: &str,
    forwarded_proto: Option<&str>,
    forwarded_host: Option<&str>,
) -> Option<Vec<(String, String)>> {
    if !origin_allowed(
        origin,
        allowed,
        scheme,
        host,
        forwarded_proto,
        forwarded_host,
    ) {
        return None;
    }
    let origin = origin?.trim().to_owned();
    Some(vec![
        ("Access-Control-Allow-Origin".to_owned(), origin),
        ("Vary".to_owned(), "Origin".to_owned()),
        (
            "Access-Control-Allow-Methods".to_owned(),
            "GET, POST, PUT, PATCH, DELETE, OPTIONS".to_owned(),
        ),
        (
            "Access-Control-Allow-Headers".to_owned(),
            "Authorization, Content-Type, Accept, X-Request-ID, Idempotency-Key".to_owned(),
        ),
        ("Access-Control-Max-Age".to_owned(), "600".to_owned()),
    ])
}

/// The old callable for Socket.IO; the new program has no Socket.IO, but the rule is the same.
pub fn socketio_origin_allowed(
    origin: Option<&str>,
    allowed: &[String],
    scheme: &str,
    host: &str,
    forwarded_proto: Option<&str>,
    forwarded_host: Option<&str>,
) -> bool {
    origin_allowed(
        origin,
        allowed,
        scheme,
        host,
        forwarded_proto,
        forwarded_host,
    )
}
