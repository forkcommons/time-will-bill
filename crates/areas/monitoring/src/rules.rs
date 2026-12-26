//! The rules of the old monitoring code (`app/telemetry/otel_setup.py`,
//! `app/utils/hardening_metrics.py`, `app/utils/performance.py`, `app/utils/query_logging.py`).

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

/// The buckets of `http.server.duration` in seconds (`_HTTP_DURATION_BOUNDARIES`).
pub const HTTP_DURATION_BOUNDARIES: &[f64] = &[0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];

/// The default buckets of the old Prometheus `tt_request_latency_seconds` histogram.
pub const PROM_LATENCY_BOUNDARIES: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

/// The buckets of the old `tt_scheduler_job_duration_seconds` histogram.
pub const JOB_DURATION_BOUNDARIES: &[f64] =
    &[0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 15.0, 60.0, 300.0];

/// The buckets of the old `tt_outbound_http_latency_seconds` histogram.
pub const OUTBOUND_LATENCY_BOUNDARIES: &[f64] = &[0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0];

/// The old `_env_bool`: unset or empty is the default; `1, true, yes, on` is true.
pub fn env_bool(raw: Option<&str>, default: bool) -> bool {
    let Some(text) = raw.map(str::trim).filter(|t| !t.is_empty()) else {
        return default;
    };
    matches!(
        text.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// `_status_class`: 2xx, 3xx, 4xx or 5xx.
pub fn status_class(status_code: u16) -> &'static str {
    match status_code {
        500.. => "5xx",
        400.. => "4xx",
        300.. => "3xx",
        _ => "2xx",
    }
}

/// `_normalize_otlp_base`: the collector address without a trailing `/v1/logs` or `/`.
pub fn normalize_otlp_base(endpoint: &str) -> String {
    let mut base = endpoint.trim().trim_end_matches('/').to_owned();
    if base.ends_with("/v1/logs") {
        base.truncate(base.len() - "/v1/logs".len());
    } else if base.ends_with("/logs")
        && base.contains("/v1/")
        && let Some(idx) = base.rfind("/v1/logs")
    {
        base.truncate(idx);
    }
    base
}

/// `_build_otlp_auth_header`: a Basic header from `Basic ...`, `instance:token`, or a token.
pub fn build_otlp_auth_header(token: &str) -> String {
    let value = token.trim();
    if value.to_ascii_lowercase().starts_with("basic ") {
        return value.to_owned();
    }
    if value.contains(':') {
        format!("Basic {}", STANDARD.encode(value.as_bytes()))
    } else {
        format!("Basic {value}")
    }
}

/// Takes at most `max` letters of a text.
pub fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// `_safe_job_id`: the name of a job, at most 128 letters; empty is `unknown`.
pub fn safe_job_id(job_id: Option<&str>) -> String {
    let text = job_id
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or("unknown");
    truncate_chars(text, 128)
}

/// `_host_label`: the host of an address without the port, in small letters.
pub fn host_label(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return "unknown".to_owned();
    };
    let host = parsed
        .host_str()
        .map(str::to_ascii_lowercase)
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    truncate_chars(&host, 128)
}

/// `host_from_url`: the same helper for callers that have a whole address.
pub fn host_from_url(url: &str) -> String {
    host_label(url)
}

/// `_flatten_attrs`: leaves strings, numbers and booleans; texts the rest; drops `null`.
pub fn flatten_attrs(attrs: &serde_json::Map<String, Value>) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for (key, value) in attrs {
        match value {
            Value::Null => {}
            Value::String(_) | Value::Number(_) | Value::Bool(_) => {
                out.insert(key.clone(), value.clone());
            }
            other => {
                out.insert(key.clone(), Value::String(other.to_string()));
            }
        }
    }
    out
}

/// Parses a `Retry-After` header with seconds. Returns `None` for an HTTP date, which the
/// callers treat as "wait the next interval" (see tools/services/*/SOURCE.md).
pub fn retry_after_seconds(value: &str) -> Option<i64> {
    value.trim().parse::<i64>().ok().map(|s| s.clamp(1, 3600))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn env_bool_accepts_the_old_truthy_words() {
        for word in ["1", "true", "TRUE", " yes ", "On"] {
            assert!(env_bool(Some(word), false), "{word}");
        }
        for word in ["0", "false", "no", "off", "maybe"] {
            assert!(!env_bool(Some(word), true), "{word}");
        }
        assert!(env_bool(None, true));
        assert!(!env_bool(Some("  "), false));
    }

    #[test]
    fn otlp_connection_and_auth_header_follow_the_old_rules() {
        assert_eq!(
            normalize_otlp_base("https://otel.example/otlp/"),
            "https://otel.example/otlp"
        );
        assert_eq!(
            normalize_otlp_base("https://otel.example/otlp/v1/logs"),
            "https://otel.example/otlp"
        );
        assert_eq!(
            normalize_otlp_base("https://otel.example/otlp/v1/logs/"),
            "https://otel.example/otlp"
        );
        assert_eq!(
            normalize_otlp_base("https://otel.example/otlp"),
            "https://otel.example/otlp"
        );
        assert_eq!(build_otlp_auth_header("Basic abc"), "Basic abc");
        assert_eq!(build_otlp_auth_header(" basic abc "), "basic abc");
        assert_eq!(build_otlp_auth_header("plain"), "Basic plain");
        // base64("user:pass") = dXNlcjpwYXNz
        assert_eq!(build_otlp_auth_header("user:pass"), "Basic dXNlcjpwYXNz");
    }

    #[test]
    fn status_class_host_label_and_job_id_are_cut_as_before() {
        assert_eq!(status_class(200), "2xx");
        assert_eq!(status_class(302), "3xx");
        assert_eq!(status_class(404), "4xx");
        assert_eq!(status_class(503), "5xx");
        assert_eq!(
            host_from_url("https://Example.COM:4318/v1/metrics"),
            "example.com"
        );
        assert_eq!(host_label("not an address"), "unknown");
        assert_eq!(safe_job_id(Some("check_idle_timers")), "check_idle_timers");
        assert_eq!(safe_job_id(Some("")), "unknown");
        assert_eq!(safe_job_id(None), "unknown");
        assert_eq!(safe_job_id(Some(&"x".repeat(200))).len(), 128);
        assert_eq!(retry_after_seconds("5"), Some(5));
        assert_eq!(retry_after_seconds("Wed, 21 Oct 2026 07:28:00 GMT"), None);
    }

    #[test]
    fn http_duration_boundaries_match_the_old_program() {
        assert_eq!(
            HTTP_DURATION_BOUNDARIES,
            &[0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
        );
    }

    #[test]
    fn flatten_attrs_keeps_scalars_and_texts_the_rest() {
        let mut input = serde_json::Map::new();
        input.insert("s".into(), json!("text"));
        input.insert("i".into(), json!(3));
        input.insert("b".into(), json!(true));
        input.insert("n".into(), Value::Null);
        input.insert("list".into(), json!([1, 2]));
        let flat = flatten_attrs(&input);
        assert_eq!(flat.get("s"), Some(&json!("text")));
        assert_eq!(flat.get("i"), Some(&json!(3)));
        assert_eq!(flat.get("b"), Some(&json!(true)));
        assert!(!flat.contains_key("n"));
        assert_eq!(flat.get("list"), Some(&json!("[1,2]")));
    }
}
