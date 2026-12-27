//! Tests of the monitoring area through the real doors, a stand-in collector and a stand-in Sentry.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use twb_core::axum::Router;
use twb_core::axum::body::{Body, Bytes};
use twb_core::axum::extract::State;
use twb_core::axum::http::{HeaderMap, Method, StatusCode, Uri};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::axum::routing::any;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::{Area, Ctx, Error, Json, Need, Path, Result, http};
use twb_monitoring::{metrics, otel, sentry};

async fn app() -> TestApp {
    TestApp::new(vec![twb_monitoring::area()]).await
}

async fn set(app: &TestApp, key: &str, value: &str) {
    let key = key.to_owned();
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(&key, &value)).await;
}

// ---------------------------------------------------------------- stand-in server

#[derive(Clone, Debug)]
struct Saw {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Saw {
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    }
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

#[derive(Clone)]
struct StandInState {
    seen: Arc<Mutex<Vec<Saw>>>,
    rejected: Arc<Mutex<Vec<String>>>,
    mode: Arc<Mutex<String>>,
    status: Arc<AtomicU16>,
    retry_after: Arc<Mutex<Option<String>>>,
    expected_otlp_auth: Arc<Mutex<Option<String>>>,
}

struct StandIn {
    state: StandInState,
}

fn hdr(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

fn reply(status: u16, content_type: &str, body: impl Into<String>) -> Response {
    Response::builder()
        .status(StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR))
        .header("content-type", content_type)
        .body(Body::from(body.into()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn reply_with(
    status: u16,
    content_type: &str,
    body: impl Into<String>,
    name: &str,
    value: &str,
) -> Response {
    let mut r = reply(status, content_type, body);
    if let Ok(v) = twb_core::axum::http::HeaderValue::from_str(value)
        && let Ok(n) = twb_core::axum::http::HeaderName::from_bytes(name.as_bytes())
    {
        r.headers_mut().insert(n, v);
    }
    r
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn snake_keys(value: &Value, found: &mut Vec<String>) {
    const BAD: &[&str] = &[
        "resource_metrics",
        "scope_metrics",
        "resource_spans",
        "scope_spans",
        "data_points",
        "start_time_unix_nano",
        "time_unix_nano",
        "end_time_unix_nano",
        "explicit_bounds",
        "bucket_counts",
        "aggregation_temporality",
        "is_monotonic",
        "parent_span_id",
        "trace_id",
        "span_id",
        "string_value",
        "int_value",
        "double_value",
        "bool_value",
    ];
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                if BAD.contains(&key.as_str()) {
                    found.push(key.clone());
                }
                snake_keys(inner, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| snake_keys(v, found)),
        _ => {}
    }
}

fn validate_attributes(value: &Value, where_: &str, problems: &mut Vec<String>) {
    let Some(items) = value.as_array() else {
        problems.push(format!("{where_}: attributes is not an array"));
        return;
    };
    for item in items {
        if !item["key"].is_string() {
            problems.push(format!("{where_}: attribute key is not a string"));
        }
        let v = &item["value"];
        let ok = v.is_object()
            && v.as_object().is_some_and(|m| {
                m.len() == 1
                    && m.keys().all(|k| {
                        matches!(
                            k.as_str(),
                            "stringValue" | "boolValue" | "intValue" | "doubleValue"
                        )
                    })
            });
        if !ok {
            problems.push(format!("{where_}: attribute value has a wrong shape: {v}"));
        }
        if let Some(int) = v.get("intValue").and_then(Value::as_str)
            && int.parse::<i64>().is_err()
        {
            problems.push(format!("{where_}: intValue must be a decimal string"));
        }
    }
}

fn validate_otlp(path: &str, body: &Value, problems: &mut Vec<String>) {
    let mut bad = Vec::new();
    snake_keys(body, &mut bad);
    for key in bad {
        problems.push(format!("snake_case key {key} is not allowed in OTLP JSON"));
    }
    if path == "/v1/metrics" {
        let Some(rms) = body["resourceMetrics"].as_array() else {
            problems.push("metrics body has no resourceMetrics array".into());
            return;
        };
        if rms.is_empty() {
            problems.push("resourceMetrics is empty".into());
        }
        for rm in rms {
            validate_attributes(
                &rm["resource"]["attributes"],
                "resourceMetrics.resource",
                problems,
            );
            let Some(sms) = rm["scopeMetrics"].as_array() else {
                problems.push("scopeMetrics is not an array".into());
                continue;
            };
            for sm in sms {
                if !sm["scope"]["name"].is_string() {
                    problems.push("scope.name is not a string".into());
                }
                let Some(list) = sm["metrics"].as_array() else {
                    problems.push("metrics is not an array".into());
                    continue;
                };
                for metric in list {
                    let Some(name) = metric["name"].as_str() else {
                        problems.push("metric name is not a string".into());
                        continue;
                    };
                    let kinds = ["sum", "histogram", "gauge"]
                        .iter()
                        .filter(|k| metric.get(**k).is_some())
                        .count();
                    if kinds != 1 {
                        problems.push(format!("metric {name} must have exactly one data kind"));
                    }
                    if let Some(sum) = metric.get("sum") {
                        if !sum["aggregationTemporality"].is_i64() {
                            problems
                                .push(format!("{name}: aggregationTemporality must be an integer"));
                        }
                        if !sum["isMonotonic"].is_boolean() {
                            problems.push(format!("{name}: isMonotonic must be a boolean"));
                        }
                        let Some(points) = sum["dataPoints"].as_array() else {
                            problems.push(format!("{name}: dataPoints is not an array"));
                            continue;
                        };
                        for point in points {
                            if !point["startTimeUnixNano"].is_string()
                                || !point["timeUnixNano"].is_string()
                            {
                                problems.push(format!("{name}: times must be decimal strings"));
                            }
                            if !point["asInt"].is_string() && !point["asDouble"].is_number() {
                                problems.push(format!("{name}: data point value is missing"));
                            }
                            validate_attributes(&point["attributes"], name, problems);
                        }
                    }
                    if let Some(hist) = metric.get("histogram") {
                        if !hist["aggregationTemporality"].is_i64() {
                            problems
                                .push(format!("{name}: aggregationTemporality must be an integer"));
                        }
                        let Some(points) = hist["dataPoints"].as_array() else {
                            problems.push(format!("{name}: dataPoints is not an array"));
                            continue;
                        };
                        for point in points {
                            if !point["count"].is_string() {
                                problems.push(format!("{name}: count must be a decimal string"));
                            }
                            if !point["sum"].is_number() {
                                problems.push(format!("{name}: sum must be a number"));
                            }
                            let buckets_ok = point["bucketCounts"]
                                .as_array()
                                .is_some_and(|a| a.iter().all(Value::is_string));
                            if !buckets_ok {
                                problems.push(format!("{name}: bucketCounts must be strings"));
                            }
                            let bounds_ok = point["explicitBounds"]
                                .as_array()
                                .is_some_and(|a| a.iter().all(Value::is_number));
                            if !bounds_ok {
                                problems.push(format!("{name}: explicitBounds must be numbers"));
                            }
                            let len_ok = match (
                                point["bucketCounts"].as_array(),
                                point["explicitBounds"].as_array(),
                            ) {
                                (Some(b), Some(x)) => b.len() == x.len() + 1,
                                _ => false,
                            };
                            if !len_ok {
                                problems.push(format!(
                                    "{name}: bucketCounts must have one more entry than explicitBounds"
                                ));
                            }
                            validate_attributes(&point["attributes"], name, problems);
                        }
                    }
                    if let Some(gauge) = metric.get("gauge") {
                        let Some(points) = gauge["dataPoints"].as_array() else {
                            problems.push(format!("{name}: dataPoints is not an array"));
                            continue;
                        };
                        for point in points {
                            if !point["timeUnixNano"].is_string() {
                                problems
                                    .push(format!("{name}: timeUnixNano must be a decimal string"));
                            }
                            validate_attributes(&point["attributes"], name, problems);
                        }
                    }
                }
            }
        }
    } else {
        let Some(rss) = body["resourceSpans"].as_array() else {
            problems.push("traces body has no resourceSpans array".into());
            return;
        };
        if rss.is_empty() {
            problems.push("resourceSpans is empty".into());
        }
        for rs in rss {
            validate_attributes(
                &rs["resource"]["attributes"],
                "resourceSpans.resource",
                problems,
            );
            let Some(sss) = rs["scopeSpans"].as_array() else {
                problems.push("scopeSpans is not an array".into());
                continue;
            };
            for ss in sss {
                if !ss["scope"]["name"].is_string() {
                    problems.push("scope.name is not a string".into());
                }
                let Some(spans) = ss["spans"].as_array() else {
                    problems.push("spans is not an array".into());
                    continue;
                };
                if spans.is_empty() {
                    problems.push("spans is empty".into());
                }
                for span in spans {
                    if !span["traceId"].as_str().is_some_and(|t| is_hex(t, 32)) {
                        problems.push("traceId must be 32 lowercase hex letters".into());
                    }
                    if !span["spanId"].as_str().is_some_and(|t| is_hex(t, 16)) {
                        problems.push("spanId must be 16 lowercase hex letters".into());
                    }
                    if let Some(parent) = span.get("parentSpanId")
                        && !parent.as_str().is_some_and(|t| is_hex(t, 16))
                    {
                        problems.push("parentSpanId must be 16 lowercase hex letters".into());
                    }
                    if !span["name"].is_string() {
                        problems.push("span name is not a string".into());
                    }
                    if !span["kind"].is_i64() {
                        problems.push("span kind must be an integer".into());
                    }
                    if !span["startTimeUnixNano"].is_string()
                        || !span["endTimeUnixNano"].is_string()
                    {
                        problems.push("span times must be decimal strings".into());
                    }
                    validate_attributes(&span["attributes"], "span", problems);
                }
            }
        }
    }
}

fn validate_envelope(body: &[u8], problems: &mut Vec<String>) {
    let text = String::from_utf8_lossy(body).into_owned();
    let mut lines = text.split('\n');
    let Some(header_text) = lines.next() else {
        problems.push("envelope has no header".into());
        return;
    };
    let header: Value = match serde_json::from_str(header_text) {
        Ok(v) => v,
        Err(e) => {
            problems.push(format!("envelope header is not JSON: {e}"));
            return;
        }
    };
    if !header["dsn"].is_string() {
        problems.push("envelope header needs dsn".into());
    }
    if !header["sdk"]["name"].is_string() || !header["sdk"]["version"].is_string() {
        problems.push("envelope header needs sdk name and version".into());
    }
    if !header["sent_at"]
        .as_str()
        .is_some_and(|t| t.contains('T') && t.ends_with('Z'))
    {
        problems.push("envelope header needs sent_at as RFC 3339 UTC".into());
    }
    if !header["event_id"].as_str().is_some_and(|t| is_hex(t, 32)) {
        problems.push("envelope header needs event_id as 32 lowercase hex".into());
    }
    let Some(item_text) = lines.next() else {
        problems.push("envelope has no item header".into());
        return;
    };
    let item: Value = match serde_json::from_str(item_text) {
        Ok(v) => v,
        Err(e) => {
            problems.push(format!("item header is not JSON: {e}"));
            return;
        }
    };
    let item_type = item["type"].as_str().unwrap_or("");
    if item_type != "event" && item_type != "transaction" {
        problems.push("item type must be event or transaction".into());
    }
    let Some(length) = item["length"].as_u64() else {
        problems.push("item length must be an integer".into());
        return;
    };
    let Some(payload_text) = lines.next() else {
        problems.push("envelope has no payload".into());
        return;
    };
    if payload_text.len() as u64 != length {
        problems.push(format!(
            "item length {} does not match the payload bytes {}",
            length,
            payload_text.len()
        ));
    }
    let event: Value = match serde_json::from_str(payload_text) {
        Ok(v) => v,
        Err(e) => {
            problems.push(format!("event payload is not JSON: {e}"));
            return;
        }
    };
    if item_type == "transaction" {
        if event["type"] != "transaction" {
            problems.push("transaction payload type must be transaction".into());
        }
        if !event["event_id"].as_str().is_some_and(|t| is_hex(t, 32)) {
            problems.push("transaction event_id must be 32 lowercase hex letters".into());
        }
        for key in ["timestamp", "start_timestamp"] {
            if !event[key].is_string() && !event[key].is_number() {
                problems.push(format!("transaction {key} must be a time"));
            }
        }
        if !event["transaction"].is_string() {
            problems.push("transaction name must be a string".into());
        }
        if event["transaction_info"]["source"] != "route" {
            problems.push("transaction_info.source must be route".into());
        }
        let trace = &event["contexts"]["trace"];
        if !trace["trace_id"].as_str().is_some_and(|t| is_hex(t, 32)) {
            problems.push("transaction contexts.trace.trace_id must be 32 hex".into());
        }
        if !trace["span_id"].as_str().is_some_and(|t| is_hex(t, 16)) {
            problems.push("transaction contexts.trace.span_id must be 16 hex".into());
        }
        if !trace["op"].is_string() || !trace["status"].is_string() {
            problems.push("transaction contexts.trace needs op and status".into());
        }
        return;
    }
    if !event["event_id"].as_str().is_some_and(|t| is_hex(t, 32)) {
        problems.push("event_id must be 32 lowercase hex letters".into());
    }
    if !event["timestamp"].is_string() {
        problems.push("event timestamp must be a string".into());
    }
    if !event["platform"].is_string() {
        problems.push("event platform must be a string".into());
    }
    if !matches!(
        event["level"].as_str(),
        Some("fatal" | "error" | "warning" | "info" | "debug")
    ) {
        problems.push("event level is not one of the Sentry levels".into());
    }
    if !event["logentry"]["formatted"].is_string() {
        problems.push("event logentry.formatted must be a string".into());
    }
    let values = event["exception"]["values"].as_array();
    if !values.is_some_and(|v| {
        !v.is_empty()
            && v.iter()
                .all(|e| e["type"].is_string() && e["value"].is_string())
    }) {
        problems.push("event exception.values needs type and value".into());
    }
}

async fn stand_in_handler(
    State(st): State<StandInState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    let content_type = hdr(&headers, "content-type")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut problems: Vec<String> = Vec::new();
    if method != Method::POST {
        problems.push(format!("method {method} is not POST"));
    }
    match path.as_str() {
        "/v1/metrics" | "/v1/traces" => {
            if !content_type.starts_with("application/json") {
                problems.push(format!(
                    "content-type {content_type} is not application/json"
                ));
            }
            let auth = hdr(&headers, "authorization");
            let expected = st.expected_otlp_auth.lock().expect("auth").clone();
            match (&expected, &auth) {
                (Some(want), Some(got)) if want == got => {}
                (Some(want), got) => {
                    problems.push(format!("authorization must be {want}, got {:?}", got))
                }
                (None, None) => problems.push("authorization header is missing".into()),
                (None, Some(_)) => {}
            }
            match serde_json::from_slice::<Value>(&body) {
                Ok(value) => validate_otlp(&path, &value, &mut problems),
                Err(e) => problems.push(format!("body is not JSON: {e}")),
            }
        }
        "/api/42/envelope/" => {
            if !content_type.starts_with("application/x-sentry-envelope") {
                problems.push(format!(
                    "content-type {content_type} is not application/x-sentry-envelope"
                ));
            }
            let auth = hdr(&headers, "x-sentry-auth").unwrap_or_default();
            if !auth.starts_with("Sentry ")
                || !auth.contains("sentry_version=7")
                || !auth.contains("sentry_key=publickey")
                || !auth.contains("sentry_client=twb-monitoring/")
            {
                problems.push(format!("wrong X-Sentry-Auth: {auth}"));
            }
            validate_envelope(&body, &mut problems);
        }
        _ => problems.push(format!("wrong path {path}")),
    }
    st.seen.lock().expect("seen").push(Saw {
        method: method.to_string(),
        path: path.clone(),
        headers: headers
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_owned(),
                    String::from_utf8_lossy(v.as_bytes()).into_owned(),
                )
            })
            .collect(),
        body: body.to_vec(),
    });
    if !problems.is_empty() {
        st.rejected.lock().expect("rejected").extend(problems);
        return reply(
            400,
            "application/json",
            json!({"error": "stand_in_refused"}).to_string(),
        );
    }
    let mode = st.mode.lock().expect("mode").clone();
    match mode.as_str() {
        "400" => reply(
            400,
            "application/json",
            "{\"code\":3,\"message\":\"invalid\"}",
        ),
        "401" => reply(
            401,
            "application/json",
            "{\"code\":16,\"message\":\"unauthenticated\"}",
        ),
        "403" => reply(
            403,
            "application/json",
            "{\"code\":7,\"message\":\"permission denied\"}",
        ),
        "404" => reply(
            404,
            "application/json",
            "{\"code\":5,\"message\":\"not found\"}",
        ),
        "409" => reply(
            409,
            "application/json",
            "{\"code\":10,\"message\":\"conflict\"}",
        ),
        "429" => {
            let after = st
                .retry_after
                .lock()
                .expect("retry after")
                .clone()
                .unwrap_or_else(|| "1".into());
            reply_with(
                429,
                "application/json",
                "{\"code\":8,\"message\":\"rate limited\"}",
                "retry-after",
                &after,
            )
        }
        "500" => reply(
            500,
            "application/json",
            "{\"code\":13,\"message\":\"internal\"}",
        ),
        "503" => reply(
            503,
            "application/json",
            "{\"code\":14,\"message\":\"unavailable\"}",
        ),
        "slow" => {
            tokio::time::sleep(Duration::from_millis(150)).await;
            reply(200, "application/json", "{}")
        }
        "cutoff" => Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "application/json")
            .body(Body::from_stream(tokio_stream::iter(vec![
                Ok(Bytes::from_static(b"{\"partial\":")),
                Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "cut off",
                )),
            ])))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        _ => reply(200, "application/json", "{}"),
    }
}

impl StandIn {
    async fn start(app: &TestApp, otlp_auth: Option<&str>) -> StandIn {
        let state = StandInState {
            seen: Arc::new(Mutex::new(Vec::new())),
            rejected: Arc::new(Mutex::new(Vec::new())),
            mode: Arc::new(Mutex::new("ok".to_owned())),
            status: Arc::new(AtomicU16::new(200)),
            retry_after: Arc::new(Mutex::new(None)),
            expected_otlp_auth: Arc::new(Mutex::new(otlp_auth.map(str::to_owned))),
        };
        let router = Router::new()
            .route("/v1/metrics", any(stand_in_handler))
            .route("/v1/traces", any(stand_in_handler))
            .route("/api/42/envelope/", any(stand_in_handler))
            .with_state(state.clone());
        let _base = app.stand_in(router).await;
        StandIn { state }
    }

    fn set_mode(&self, mode: &str) {
        *self.state.mode.lock().expect("mode") = mode.to_owned();
        let _ = self.state.status.load(Ordering::Relaxed);
    }

    fn set_retry_after(&self, seconds: &str) {
        *self.state.retry_after.lock().expect("retry after") = Some(seconds.to_owned());
    }

    fn seen(&self) -> Vec<Saw> {
        self.state.seen.lock().expect("seen").clone()
    }

    fn count(&self, path: &str) -> usize {
        self.seen().iter().filter(|s| s.path == path).count()
    }

    fn assert_clean(&self) {
        let rejected = self.state.rejected.lock().expect("rejected").clone();
        assert!(
            rejected.is_empty(),
            "the stand-in refused requests: {rejected:#?}"
        );
    }
}

// ---------------------------------------------------------------- a source of events and a job

async fn emit(c: Ctx, Json(input): Json<Value>) -> Result<Json<Value>> {
    let name = input["name"].as_str().unwrap_or_default().to_owned();
    let payload = input.get("payload").cloned().unwrap_or(Value::Null);
    c.write(move |tx| {
        tx.event(&name, payload)?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

fn source_area() -> Area {
    Area::new("eventsrc")
        .routes(|r| r.post("/api/v1/test/emit", Need::signed_in(), emit))
        .events(&[
            "invoice.created",
            "report.generated",
            "export.csv",
            "client.created",
        ])
        .job(twb_core::Job::every(
            "testjob.one",
            3600,
            |_app| async move { Ok(()) },
        ))
}

async fn thing(c: Ctx, Path(id): Path<String>) -> Result<Json<Value>> {
    let _ = c;
    Ok(Json(json!({"id": id})))
}

async fn failing(c: Ctx) -> Result<Json<Value>> {
    let _ = c;
    Err(Error::internal("inner detail that stays in the log"))
}

fn probes_area() -> Area {
    Area::new("probes").routes(|r| {
        r.get("/api/v1/things/{id}", Need::signed_in(), thing)
            .get("/api/v1/fail/{id}", Need::signed_in(), failing)
            .get("/api/v1/nothing", Need::signed_in(), failing)
    })
}

// ---------------------------------------------------------------- tests
async fn counter_rows(app: &TestApp) -> Vec<(String, String, i64)> {
    app.read(|r| {
        let mut q =
            r.prepare("SELECT name, labels, value FROM monitoring_counters ORDER BY name, labels")?;
        let rows = q
            .query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, i64>(2)?,
                ))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
    .await
}

async fn histogram_rows(app: &TestApp) -> Vec<(String, String, i64)> {
    app.read(|r| {
        let mut q = r.prepare(
            "SELECT name, labels, count FROM monitoring_histograms ORDER BY name, labels",
        )?;
        let rows = q
            .query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, i64>(2)?,
                ))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
    .await
}

#[tokio::test]
async fn metrics_report_requests_jobs_and_outbound_calls() {
    let app = TestApp::new(vec![twb_monitoring::area(), source_area()]).await;
    let admin = app.admin().await;
    assert!(!admin.username.is_empty());

    let reply = app.anonymous().get("/metrics").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("text/plain; version=0.0.4; charset=utf-8")
    );
    let text = reply.text();
    for family in [
        "tt_requests_total",
        "tt_request_latency_seconds",
        "tt_scheduler_job_success_total",
        "tt_scheduler_job_failure_total",
        "tt_scheduler_job_duration_seconds",
        "tt_outbound_http_requests_total",
        "tt_outbound_http_latency_seconds",
    ] {
        assert!(
            text.contains(&format!("# HELP {family} ")),
            "missing {family}"
        );
        assert!(
            text.contains(&format!("# TYPE {family} ")),
            "missing TYPE {family}"
        );
    }
    // The request hook records the scrape after its reply went out: the next scrape shows it.
    let text = app.anonymous().get("/metrics").await.text();
    assert!(
        text.contains(
            "tt_requests_total{endpoint=\"/metrics\",http_status=\"200\",method=\"GET\"} 1"
        ),
        "{text}"
    );
    assert!(text.contains("tt_request_latency_seconds_count{endpoint=\"/metrics\"} 1"));

    // The key protects /metrics when the office sets one.
    set(&app, "metrics_token", "secret-key").await;
    assert_eq!(app.anonymous().get("/metrics").await.status, 401);
    assert_eq!(
        app.anonymous().get("/metrics?token=wrong").await.status,
        401
    );
    let header = app.anonymous().with_header("x-metrics-token", "secret-key");
    assert_eq!(header.get("/metrics").await.status, 200);
    assert_eq!(
        app.anonymous()
            .get("/metrics?token=secret-key")
            .await
            .status,
        200
    );
    // The refused scrapes were counted too.
    let text = header.get("/metrics").await.text();
    assert!(
        text.contains(
            "tt_requests_total{endpoint=\"/metrics\",http_status=\"401\",method=\"GET\"} 2"
        ),
        "{text}"
    );

    // A job that ran in the program is counted once.
    app.run_job("testjob.one").await;
    app.run_job("monitoring.export").await;
    let text = header.get("/metrics").await.text();
    assert!(
        text.contains("tt_scheduler_job_success_total{job_id=\"testjob.one\"} 1"),
        "{text}"
    );
    assert!(text.contains("tt_scheduler_job_duration_seconds_count{job_id=\"testjob.one\"} 1"));
    app.run_job("monitoring.export").await;
    let text = header.get("/metrics").await.text();
    assert!(text.contains("tt_scheduler_job_success_total{job_id=\"testjob.one\"} 1"));

    // A failed job run in the table gives the failure counter and its duration.
    app.write(|tx| {
        tx.execute(
            "INSERT INTO core_job_runs (name, last_started_at, last_finished_at, ok, error)
             VALUES ('testjob.bad', '2026-03-04T09:00:00Z', '2026-03-04T09:00:02Z', 0, 'boom')",
            [],
        )?;
        Ok(())
    })
    .await;
    app.run_job("monitoring.export").await;
    let text = header.get("/metrics").await.text();
    assert!(text.contains("tt_scheduler_job_failure_total{job_id=\"testjob.bad\"} 1"));
    assert!(text.contains("tt_scheduler_job_duration_seconds_sum{job_id=\"testjob.bad\"} 2"));

    // Outbound HTTP observations of the old hardening helper.
    metrics::observe_outbound_http(&app.app, "Example.COM", "ok", 0.2)
        .await
        .expect("observe");
    let text = header.get("/metrics").await.text();
    assert!(
        text.contains("tt_outbound_http_requests_total{host=\"example.com\",outcome=\"ok\"} 1"),
        "{text}"
    );
    assert!(text.contains("tt_outbound_http_latency_seconds_count{host=\"example.com\"} 1"));
}

#[tokio::test]
async fn the_request_hook_counts_every_route_and_adds_traceparent_when_tracing_is_on() {
    let app = TestApp::new(vec![twb_monitoring::area(), probes_area()]).await;
    let admin = app.admin().await;
    let reply = admin.get("/api/v1/things/42?secret=query").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert!(!reply.headers.contains_key("traceparent"));
    let rows = counter_rows(&app).await;
    let (labels, value) = rows
        .iter()
        .find(|(name, labels, _)| {
            name == "tt_requests_total" && labels.contains("/api/v1/things/{id}")
        })
        .map(|(_, labels, value)| (labels, *value))
        .expect("the route pattern was counted");
    assert_eq!(value, 1, "{labels}");
    assert!(labels.contains("\"method\":\"GET\""), "{labels}");
    assert!(labels.contains("\"http_status\":\"200\""), "{labels}");
    assert!(
        !labels.contains("42") && !labels.contains("secret"),
        "{labels}"
    );

    // Turning tracing on through the settings page is remembered after that reply.
    let saved = admin
        .put(
            "/api/v1/settings/monitoring",
            json!({
                "otel_exporter_otlp_endpoint": "https://collector.example",
                "otel_exporter_otlp_token": "tok",
                "enable_tracing": true,
                "enable_metrics": false
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let traced = admin.get("/api/v1/things/7").await;
    assert_eq!(traced.status, 200, "{}", traced.json);
    let header = traced
        .headers
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .expect("traceparent when tracing is on")
        .to_owned();
    let parts: Vec<&str> = header.split('-').collect();
    assert_eq!(parts.len(), 4, "{header}");
    assert_eq!((parts[0], parts[3]), ("00", "01"), "{header}");
    assert!(is_hex(parts[1], 32) && is_hex(parts[2], 16), "{header}");

    // Off again: no header on the next reply.
    let saved = admin
        .put(
            "/api/v1/settings/monitoring",
            json!({"enable_tracing": false}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let plain = admin.get("/api/v1/things/8").await;
    assert!(!plain.headers.contains_key("traceparent"));

    // A setting saved in the program updates the quick header before the next reply, without
    // waiting for any hook after a reply.
    set(&app, "enable_tracing", "true").await;
    let direct = admin
        .send_without_waiting(Method::GET, "/api/v1/things/9", "", Vec::new())
        .await;
    assert_eq!(direct.status, 200, "{}", direct.json);
    assert!(direct.headers.contains_key("traceparent"));
    app.wait_for_hooks().await;
}

#[tokio::test]
async fn the_server_error_hook_sends_an_error_report_without_the_address_or_the_body() {
    let app = TestApp::new(vec![twb_monitoring::area(), probes_area()]).await;
    let admin = app.admin().await;
    let standin = StandIn::start(&app, None).await;
    set(&app, "sentry_dsn", "https://publickey@sentry.example/42").await;

    let reply = admin.get("/api/v1/fail/9?secret=query").await;
    assert_eq!(reply.status, 500, "{}", reply.json);
    assert_eq!(app.read(sentry::pending_count).await, 1);
    // A client error is not a server error and sends nothing.
    let missing = app.anonymous().get("/api/v1/not-there").await;
    assert_eq!(missing.status, 404);
    assert_eq!(app.read(sentry::pending_count).await, 1);

    app.run_job("monitoring.export").await;
    standin.assert_clean();
    let seen = standin.seen();
    let envelope = seen
        .iter()
        .find(|s| s.path == "/api/42/envelope/")
        .expect("an error report");
    let text = String::from_utf8_lossy(&envelope.body).into_owned();
    let event: Value =
        serde_json::from_str(text.split('\n').nth(2).expect("event")).expect("event json");
    assert_eq!(event["exception"]["values"][0]["type"], "internal");
    assert_eq!(
        event["logentry"]["formatted"],
        "Something went wrong. The log file has the details."
    );
    assert_eq!(event["extra"]["method"], "GET");
    assert_eq!(event["extra"]["route"], "/api/v1/fail/{id}");
    for secret in ["secret=query", "inner detail", "/fail/9"] {
        assert!(!text.contains(secret), "{secret} leaked: {text}");
    }
}

#[tokio::test]
async fn the_outside_call_hook_counts_calls_of_core_http_with_the_host_only() {
    let app = TestApp::new(vec![twb_monitoring::area()]).await;
    let _admin = app.admin().await;
    let router = Router::new()
        .route("/ok", any(|| async { StatusCode::OK }))
        .route("/bad", any(|| async { StatusCode::INTERNAL_SERVER_ERROR }));
    app.stand_in(router).await;
    app.app
        .send(http::Request::get(
            "https://api.example.com/ok?token=secret",
        ))
        .await
        .expect("ok call");
    app.app
        .send(http::Request::get("https://api.example.com/bad"))
        .await
        .expect("bad call");
    app.wait_for_hooks().await;
    let text = app.anonymous().get("/metrics").await.text();
    assert!(
        text.contains("tt_outbound_http_requests_total{host=\"api.example.com\",outcome=\"ok\"} 1"),
        "{text}"
    );
    assert!(
        text.contains(
            "tt_outbound_http_requests_total{host=\"api.example.com\",outcome=\"http_error\"} 1"
        ),
        "{text}"
    );
    assert!(
        !text.contains("secret") && !text.contains("/ok?token"),
        "{text}"
    );
}

#[tokio::test]
async fn settings_page_reads_and_saves_with_the_permission() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    assert_eq!(member.get("/api/v1/settings/monitoring").await.status, 403);
    assert_eq!(
        member
            .put(
                "/api/v1/settings/monitoring",
                json!({"enable_tracing": false})
            )
            .await
            .status,
        403
    );
    assert_eq!(member.get("/api/v1/monitoring/status").await.status, 403);

    let read = admin.get("/api/v1/settings/monitoring").await;
    assert_eq!(read.status, 200, "{}", read.json);
    assert_eq!(read.json["enable_tracing"], true);
    assert_eq!(read.json["enable_metrics"], true);
    assert_eq!(read.json["otel_exporter_otlp_endpoint"], "");
    assert_eq!(read.json["otel_exporter_otlp_token"], "");
    assert_eq!(read.json["otel_metrics_export_interval_ms"], 60000);
    assert_eq!(read.json["deployment_env"], "production");
    assert_eq!(read.json["otel_debug_logging"], false);
    assert_eq!(read.json["sentry_dsn"], "");
    assert_eq!(read.json["sentry_traces_rate"], 0);
    assert_eq!(read.json["metrics_token"], "");

    let saved = admin
        .put(
            "/api/v1/settings/monitoring",
            json!({
                "otel_exporter_otlp_endpoint": "https://collector.example",
                "otel_exporter_otlp_token": "user:pass",
                "otel_metrics_export_interval_ms": "5000",
                "enable_tracing": false,
                "enable_metrics": false,
                "deployment_env": "staging",
                "otel_debug_logging": true,
                "sentry_dsn": "https://publickey@sentry.example/42",
                "sentry_traces_rate": "0.25",
                "metrics_token": "key-1"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(
        saved.json["otel_exporter_otlp_endpoint"],
        "https://collector.example"
    );
    assert_eq!(saved.json["otel_exporter_otlp_token"], "");
    assert_eq!(saved.json["metrics_token"], "");
    assert_eq!(saved.json["otel_metrics_export_interval_ms"], 5000);
    assert_eq!(saved.json["enable_tracing"], false);
    assert_eq!(saved.json["sentry_dsn"], "");
    assert_eq!(saved.json["sentry_traces_rate"], 0.25);

    let status = admin.get("/api/v1/monitoring/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["otlp_endpoint"], "https://collector.example");
    assert_eq!(status.json["otlp_token_set"], true);
    assert_eq!(status.json["otel_configured"], true);
    assert_eq!(status.json["tracing_active"], false);
    assert_eq!(status.json["metrics_active"], false);
    assert_eq!(status.json["export_interval_ms"], 5000);
    assert_eq!(status.json["deployment_env"], "staging");
    assert_eq!(status.json["otel_debug_logging"], true);
    assert_eq!(status.json["sentry_dsn_set"], true);
    assert_eq!(status.json["sentry_enabled"], true);
    assert_eq!(status.json["sentry_traces_rate"], 0.25);
    assert_eq!(status.json["metrics_token_set"], true);
    assert_eq!(status.json["metrics_path"], "/metrics");
    assert_eq!(status.json["active_timers"], 0);
    assert_eq!(status.json["pending_errors"], 0);
    assert!(status.json["last_metrics_export_at"].is_null());
    assert!(status.json["last_traces_export_at"].is_null());
    assert_eq!(status.json["install_id"].as_str().map(str::len), Some(32));

    // Turn the flags on: now the collector is active.
    admin
        .put(
            "/api/v1/settings/monitoring",
            json!({"enable_tracing": true, "enable_metrics": true}),
        )
        .await;
    let status = admin.get("/api/v1/monitoring/status").await;
    assert_eq!(status.json["tracing_active"], true);
    assert_eq!(status.json["metrics_active"], true);

    // Wrong values stay at the field.
    let bad = admin
        .put(
            "/api/v1/settings/monitoring",
            json!({"otel_metrics_export_interval_ms": "0"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["otel_metrics_export_interval_ms"].is_string());
    let bad = admin
        .put(
            "/api/v1/settings/monitoring",
            json!({"sentry_traces_rate": "abc"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["sentry_traces_rate"].is_string());
}

#[tokio::test]
async fn export_allowed_and_connection_follow_the_settings() {
    let app = app().await;
    let _admin = app.admin().await;
    assert!(!app.read(otel::export_allowed).await);
    assert!(app.read(otel::resolve_otlp_connection).await.is_none());
    assert!(!app.read(otel::is_otel_tracing_active).await);
    assert!(!app.read(otel::is_otel_metrics_active).await);
    assert_eq!(app.read(otel::deployment_environment).await, "production");
    assert_eq!(
        app.read(otel::metric_attrs).await["environment"],
        "production"
    );
    assert_eq!(otel::app_version(), env!("CARGO_PKG_VERSION"));

    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://otel.example/otlp/v1/logs",
    )
    .await;
    assert!(!app.read(otel::export_allowed).await);
    set(&app, "otel_exporter_otlp_token", "instance:token").await;
    let (base, headers) = app
        .read(otel::resolve_otlp_connection)
        .await
        .expect("connection");
    assert_eq!(base, "https://otel.example/otlp");
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].0, "Authorization");
    // base64("instance:token") = aW5zdGFuY2U6dG9rZW4=
    assert_eq!(headers[0].1, "Basic aW5zdGFuY2U6dG9rZW4=");
    assert!(app.read(otel::export_allowed).await);
    assert!(app.read(otel::is_otel_tracing_active).await);
    assert!(app.read(otel::is_otel_metrics_active).await);

    set(&app, "enable_tracing", "false").await;
    set(&app, "enable_metrics", "false").await;
    assert!(app.read(otel::export_allowed).await);
    assert!(!app.read(otel::is_otel_tracing_active).await);
    assert!(!app.read(otel::is_otel_metrics_active).await);

    // An empty endpoint clears the connection at once (no cache to invalidate).
    set(&app, "otel_exporter_otlp_endpoint", "").await;
    assert!(!app.read(otel::export_allowed).await);

    set(&app, "deployment_env", "staging").await;
    assert_eq!(app.read(otel::deployment_environment).await, "staging");
    assert_eq!(app.read(otel::metric_attrs).await["environment"], "staging");
    set(&app, "deployment_env", "").await;
    assert_eq!(app.read(otel::deployment_environment).await, "production");
}

#[tokio::test]
async fn install_id_is_made_once_and_user_id_never_goes_on_spans() {
    let app = app().await;
    let first = otel::install_id_attr(&app.app).await.expect("install id");
    let second = otel::install_id_attr(&app.app).await.expect("install id");
    assert_eq!(first["install_id"].len(), 32);
    assert_eq!(first, second);
    assert!(otel::trace_user_attrs(Some(7)).is_empty());
    assert!(otel::trace_user_attrs(None).is_empty());
}

#[tokio::test]
async fn business_span_records_a_trace_and_traceparent() {
    let app = app().await;
    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://collector.example",
    )
    .await;
    set(&app, "otel_exporter_otlp_token", "tok").await;

    assert!(otel::get_trace_context_for_logs().is_empty());
    assert!(otel::traceparent_headers().is_empty());
    let mut empty: Vec<(String, String)> = Vec::new();
    otel::inject_traceparent_headers(&mut empty);
    assert!(empty.is_empty());

    let mut attrs = serde_json::Map::new();
    attrs.insert("page".into(), json!("/invoices"));
    attrs.insert("nothing".into(), Value::Null);
    let inside = otel::business_span(&app.app, "invoice.create", Some(9), attrs, || async {
        let ctx = otel::get_trace_context_for_logs();
        let mut headers: Vec<(String, String)> = Vec::new();
        otel::inject_traceparent_headers(&mut headers);
        // Nested: same trace, parent is the outer span.
        let mut inner_attrs = serde_json::Map::new();
        inner_attrs.insert("step".into(), json!("pdf"));
        let _inner = otel::business_span(
            &app.app,
            "invoice.generate_pdf",
            None,
            inner_attrs,
            || async { Ok(otel::get_trace_context_for_logs()) },
        )
        .await?;
        Ok((ctx, headers))
    })
    .await
    .expect("span");
    let (ctx, headers) = inside;
    let trace_id = ctx.get("trace_id").expect("trace id");
    let span_id = ctx.get("span_id").expect("span id");
    assert!(is_hex(trace_id, 32));
    assert!(is_hex(span_id, 16));
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].0, "traceparent");
    assert_eq!(headers[0].1, format!("00-{trace_id}-{span_id}-01"));

    let rows = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT trace_id, span_id, parent_span_id, name, attributes FROM monitoring_spans ORDER BY id",
            )?;
            let rows = q
                .query_map([], |x| {
                    Ok((
                        x.get::<_, String>(0)?,
                        x.get::<_, String>(1)?,
                        x.get::<_, Option<String>>(2)?,
                        x.get::<_, String>(3)?,
                        x.get::<_, String>(4)?,
                    ))
                })?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await
        ;
    assert_eq!(rows.len(), 2);
    let (row_trace, row_span, parent, name, attrs_text) = &rows[0];
    assert_eq!(row_trace, trace_id);
    assert_eq!(row_span, span_id);
    assert!(parent.is_none());
    assert_eq!(name, "invoice.create");
    let parsed: Value = serde_json::from_str(attrs_text).expect("attrs");
    assert_eq!(parsed["page"], "/invoices");
    assert!(parsed.get("nothing").is_none());
    assert_eq!(parsed["install_id"].as_str().map(str::len), Some(32));
    assert!(parsed.get("user_id").is_none(), "{parsed}");

    // The inner span hangs under the first.
    let (inner_trace, _, inner_parent, inner_name, _) = &rows[1];
    assert_eq!(inner_trace, trace_id);
    assert_eq!(inner_name, "invoice.generate_pdf");
    assert_eq!(inner_parent.as_deref(), Some(span_id.as_str()));

    set(&app, "enable_tracing", "false").await;
    let ctx = otel::business_span(
        &app.app,
        "not.traced",
        None,
        serde_json::Map::new(),
        || async { Ok(otel::get_trace_context_for_logs()) },
    )
    .await
    .expect("no span");
    assert!(ctx.is_empty());
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM monitoring_spans", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 2);
}

#[tokio::test]
async fn otel_export_sends_metrics_and_spans_to_the_stand_in() {
    let app = TestApp::new(vec![twb_monitoring::area()]).await;
    let admin = app.admin().await;
    let standin = StandIn::start(&app, Some("Basic dXNlcjpwYXNz")).await;
    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://collector.example",
    )
    .await;
    set(&app, "otel_exporter_otlp_token", "user:pass").await;
    set(&app, "otel_metrics_export_interval_ms", "1000").await;
    set(&app, "deployment_env", "staging").await;

    // One active timer.
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, created_at, updated_at)
             VALUES (?1, '2026-03-04', '2026-03-04T09:00:00Z', '2026-03-04T09:00:00Z', '2026-03-04T09:00:00Z')",
            [admin.user_id],
        )?;
        Ok(())
    })
    .await;

    otel::record_http_server_metrics(&app.app, "GET", "/api/v1/things", 200, 0.12)
        .await
        .expect("http");
    otel::record_http_server_metrics(&app.app, "POST", "/api/v1/things", 500, 0.02)
        .await
        .expect("http error");
    otel::record_invoice_created(&app.app)
        .await
        .expect("invoice");
    otel::record_invoice_duration_seconds(&app.app, 0.5, "pdf")
        .await
        .expect("invoice duration");
    otel::record_report_generated(&app.app)
        .await
        .expect("report");
    otel::record_export_duration_seconds(&app.app, 1.5, "csv")
        .await
        .expect("export");
    otel::record_background_job_outcome(&app.app, "check_idle_timers", true)
        .await
        .expect("job");
    otel::record_webhook_delivery(&app.app, "invoice.paid", false)
        .await
        .expect("webhook");
    let mut span_attrs = serde_json::Map::new();
    span_attrs.insert("page".into(), json!("/invoices"));
    span_attrs.insert("ok".into(), json!(true));
    span_attrs.insert("count".into(), json!(3));
    otel::business_span(
        &app.app,
        "invoice.create",
        Some(admin.user_id),
        span_attrs,
        || async { Ok(()) },
    )
    .await
    .expect("span");

    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/metrics"), 1);
    assert_eq!(standin.count("/v1/traces"), 1);

    let seen = standin.seen();
    let metrics_saw = seen
        .iter()
        .find(|s| s.path == "/v1/metrics")
        .expect("metrics");
    assert_eq!(metrics_saw.method, "POST");
    assert_eq!(
        metrics_saw.header("authorization").as_deref(),
        Some("Basic dXNlcjpwYXNz")
    );
    assert!(
        metrics_saw
            .header("content-type")
            .unwrap_or_default()
            .starts_with("application/json")
    );
    let body = metrics_saw.json();
    let resource_attrs = body["resourceMetrics"][0]["resource"]["attributes"]
        .as_array()
        .expect("resource attrs");
    let attr = |list: &[Value], key: &str| -> String {
        list.iter()
            .find(|a| a["key"] == key)
            .and_then(|a| a["value"]["stringValue"].as_str())
            .unwrap_or("")
            .to_owned()
    };
    assert_eq!(attr(resource_attrs, "service.name"), "timetracker");
    assert_eq!(attr(resource_attrs, "service.version"), otel::app_version());
    assert_eq!(attr(resource_attrs, "deployment.environment"), "staging");

    let metrics = body["resourceMetrics"][0]["scopeMetrics"][0]["metrics"]
        .as_array()
        .expect("metrics");
    let names: Vec<&str> = metrics.iter().filter_map(|m| m["name"].as_str()).collect();
    for name in [
        "http.server.duration",
        "http.server.requests",
        "http.server.errors",
        "timetracker.invoice.created",
        "timetracker.invoice.duration",
        "timetracker.report.generated",
        "timetracker.export.duration",
        "background_job.success",
        "webhook.delivery.failure",
        "timetracker.active_timers",
    ] {
        assert!(names.contains(&name), "missing {name}; have {names:?}");
    }
    assert!(names.iter().all(|n| !n.starts_with("tt_")), "{names:?}");
    assert!(!names.contains(&"background_job.failure"));
    assert!(!names.contains(&"webhook.delivery.success"));

    let metric = |name: &str| metrics.iter().find(|m| m["name"] == name).expect(name);
    let point_attr = |point: &Value, key: &str| -> String {
        point["attributes"]
            .as_array()
            .and_then(|list| {
                list.iter()
                    .find(|a| a["key"] == key)
                    .and_then(|a| a["value"]["stringValue"].as_str())
                    .map(str::to_owned)
            })
            .unwrap_or_default()
    };

    // The histogram has method and status_class, never the route, and the old boundaries.
    let duration = &metric("http.server.duration")["histogram"]["dataPoints"][0];
    assert_eq!(point_attr(duration, "environment"), "staging");
    assert_eq!(point_attr(duration, "http.method"), "GET");
    assert_eq!(point_attr(duration, "status_class"), "2xx");
    assert!(
        duration["attributes"]
            .as_array()
            .is_some_and(|a| !a.iter().any(|x| x["key"] == "http.route"))
    );
    assert_eq!(
        duration["explicitBounds"],
        json!([0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0])
    );
    assert_eq!(duration["count"], "1");
    assert_eq!(duration["sum"], 0.12);
    assert_eq!(
        duration["bucketCounts"],
        json!(["0", "0", "1", "0", "0", "0", "0", "0", "0"])
    );

    // The request counter keeps the route.
    let requests = metric("http.server.requests")["sum"]["dataPoints"]
        .as_array()
        .expect("requests");
    assert_eq!(requests.len(), 2);
    let get = requests
        .iter()
        .find(|p| point_attr(p, "http.method") == "GET")
        .expect("GET point");
    assert_eq!(point_attr(get, "http.route"), "/api/v1/things");
    assert_eq!(point_attr(get, "status_class"), "2xx");
    assert_eq!(get["asInt"], "1");
    let post = requests
        .iter()
        .find(|p| point_attr(p, "http.method") == "POST")
        .expect("POST point");
    assert_eq!(point_attr(post, "status_class"), "5xx");

    let errors = &metric("http.server.errors")["sum"]["dataPoints"][0];
    assert_eq!(point_attr(errors, "http.method"), "POST");
    assert_eq!(point_attr(errors, "status_class"), "5xx");
    assert!(
        errors["attributes"]
            .as_array()
            .is_some_and(|a| !a.iter().any(|x| x["key"] == "http.route"))
    );

    assert_eq!(
        metric("timetracker.invoice.created")["sum"]["dataPoints"][0]["asInt"],
        "1"
    );
    assert_eq!(
        metric("timetracker.report.generated")["sum"]["dataPoints"][0]["asInt"],
        "1"
    );
    let inv_dur = &metric("timetracker.invoice.duration")["histogram"]["dataPoints"][0];
    assert_eq!(point_attr(inv_dur, "operation"), "pdf");
    assert_eq!(inv_dur["count"], "1");
    let export_dur = &metric("timetracker.export.duration")["histogram"]["dataPoints"][0];
    assert_eq!(point_attr(export_dur, "export_kind"), "csv");
    let job = &metric("background_job.success")["sum"]["dataPoints"][0];
    assert_eq!(point_attr(job, "job_id"), "check_idle_timers");
    let hook = &metric("webhook.delivery.failure")["sum"]["dataPoints"][0];
    assert_eq!(point_attr(hook, "event_type"), "invoice.paid");
    let gauge = &metric("timetracker.active_timers")["gauge"]["dataPoints"][0];
    assert_eq!(gauge["asInt"], "1");
    assert_eq!(point_attr(gauge, "environment"), "staging");

    let traces_saw = seen
        .iter()
        .find(|s| s.path == "/v1/traces")
        .expect("traces");
    assert_eq!(
        traces_saw.header("authorization").as_deref(),
        Some("Basic dXNlcjpwYXNz")
    );
    let traces = traces_saw.json();
    assert_eq!(
        traces["resourceSpans"][0]["resource"]["attributes"]
            .as_array()
            .map(|a| attr(a, "deployment.environment")),
        Some("staging".to_owned())
    );
    assert_eq!(
        traces["resourceSpans"][0]["scopeSpans"][0]["scope"]["name"],
        "timetracker.business"
    );
    let span = &traces["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
    assert!(span["traceId"].as_str().is_some_and(|t| is_hex(t, 32)));
    assert!(span["spanId"].as_str().is_some_and(|t| is_hex(t, 16)));
    assert_eq!(span["name"], "invoice.create");
    assert_eq!(span["kind"], 1);
    assert!(span["startTimeUnixNano"].is_string());
    assert!(span["endTimeUnixNano"].is_string());
    assert!(span.get("parentSpanId").is_none());
    let span_attrs = span["attributes"].as_array().expect("span attrs");
    assert_eq!(attr(span_attrs, "page"), "/invoices");
    assert_eq!(attr(span_attrs, "install_id").len(), 32);
    assert!(
        span_attrs
            .iter()
            .any(|a| a["key"] == "ok" && a["value"]["boolValue"] == true)
    );
    assert!(
        span_attrs
            .iter()
            .any(|a| a["key"] == "count" && a["value"]["intValue"] == "3")
    );
    assert!(!span_attrs.iter().any(|a| a["key"] == "user_id"));

    // Both calls recorded the outbound HTTP Prometheus metrics of the collector host.
    let text = app.anonymous().get("/metrics").await.text();
    assert!(
        text.contains(
            "tt_outbound_http_requests_total{host=\"collector.example\",outcome=\"ok\"} 2"
        ),
        "{text}"
    );

    // The interval has not passed at the same second: no second export.
    app.run_job("monitoring.export").await;
    assert_eq!(standin.count("/v1/metrics"), 1);
    assert_eq!(standin.count("/v1/traces"), 1);

    // After the interval the cumulative metrics go again; the span is not sent twice.
    app.set_now("2026-03-04T10:00:01Z");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/metrics"), 2);
    assert_eq!(standin.count("/v1/traces"), 1);

    let status = admin.get("/api/v1/monitoring/status").await;
    assert_eq!(
        status.json["last_metrics_export_at"],
        "2026-03-04T10:00:01Z"
    );
    assert_eq!(status.json["last_traces_export_at"], "2026-03-04T10:00:00Z");
    assert_eq!(status.json["active_timers"], 1);
}

#[tokio::test]
async fn otel_export_retries_and_gives_up_as_the_protocol_says() {
    let app = TestApp::new(vec![twb_monitoring::area()]).await;
    let _admin = app.admin().await;
    let standin = StandIn::start(&app, Some("Basic tok")).await;
    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://collector.example",
    )
    .await;
    set(&app, "otel_exporter_otlp_token", "tok").await;
    set(&app, "otel_metrics_export_interval_ms", "1000").await;

    otel::record_invoice_created(&app.app)
        .await
        .expect("metric");
    let mut attrs = serde_json::Map::new();
    attrs.insert("k".into(), json!("v"));
    otel::business_span(&app.app, "report.generate", None, attrs, || async {
        Ok(())
    })
    .await
    .expect("span");

    // 503 is retryable; the span stays for the next try.
    standin.set_mode("503");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/metrics"), 1);
    assert_eq!(standin.count("/v1/traces"), 0);
    let open: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM monitoring_spans WHERE exported_at IS NULL",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(open, 1);

    // 429 with Retry-After holds the next call until that time.
    standin.set_mode("429");
    standin.set_retry_after("5");
    app.set_now("2026-03-04T10:00:02Z");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/metrics"), 2);
    assert_eq!(standin.count("/v1/traces"), 0);
    // Inside the wait: no call, even after the interval.
    app.set_now("2026-03-04T10:00:04Z");
    app.run_job("monitoring.export").await;
    assert_eq!(standin.count("/v1/metrics"), 2);
    // After the wait: metrics and the waiting span go out.
    standin.set_mode("ok");
    app.set_now("2026-03-04T10:00:08Z");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/metrics"), 3);
    assert_eq!(standin.count("/v1/traces"), 1);

    // A cut-off connection is retried later. (Only traces are on now.)
    set(&app, "enable_metrics", "false").await;
    otel::business_span(
        &app.app,
        "report.generate",
        None,
        serde_json::Map::new(),
        || async { Ok(()) },
    )
    .await
    .expect("second span");
    standin.set_mode("cutoff");
    app.set_now("2026-03-04T10:00:10Z");
    app.run_job("monitoring.export").await;
    assert_eq!(standin.count("/v1/traces"), 2);
    let open: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM monitoring_spans WHERE exported_at IS NULL",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(open, 1);
    standin.set_mode("ok");
    app.set_now("2026-03-04T10:00:12Z");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/traces"), 3);

    // A 400 is not retried: the batch is dropped, and the collector is not called again for it.
    otel::business_span(
        &app.app,
        "report.generate",
        None,
        serde_json::Map::new(),
        || async { Ok(()) },
    )
    .await
    .expect("third span");
    standin.set_mode("400");
    app.set_now("2026-03-04T10:00:14Z");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/traces"), 4);
    let dropped: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM monitoring_spans WHERE given_up_at IS NOT NULL",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(dropped, 1);
    standin.set_mode("ok");
    app.set_now("2026-03-04T10:00:16Z");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/traces"), 4);
}

#[tokio::test]
async fn sentry_sends_error_reports_to_the_stand_in() {
    let app = TestApp::new(vec![twb_monitoring::area()]).await;
    let admin = app.admin().await;
    let standin = StandIn::start(&app, None).await;

    // Off by default: no DSN, no report kept.
    let none = sentry::capture_error(&app.app, "database", "late answer", None, "error")
        .await
        .expect("capture");
    assert!(none.is_none());
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 0);
    assert!(standin.seen().is_empty());

    set(
        &app,
        "sentry_dsn",
        "https://publickey:s3cret@sentry.example/42",
    )
    .await;
    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://collector.example",
    )
    .await;
    set(&app, "otel_exporter_otlp_token", "tok").await;

    let id = sentry::capture_error(
        &app.app,
        "database",
        "the database answered late",
        Some(&json!({"page": "/reports"})),
        "warning",
    )
    .await
    .expect("capture");
    assert!(id.is_some());
    assert_eq!(app.read(sentry::pending_count).await, 1);

    // Inside a traced span, the event carries the trace context.
    let captured_in_span = otel::business_span(
        &app.app,
        "report.generate",
        None,
        serde_json::Map::new(),
        || async {
            sentry::capture_error(&app.app, "report", "inside a span", None, "error").await
        },
    )
    .await
    .expect("capture in span");
    assert!(captured_in_span.is_some());

    let sent = sentry::flush(&app.app).await.expect("flush");
    assert_eq!(sent, 2);
    standin.assert_clean();
    let seen = standin.seen();
    let envelopes: Vec<&Saw> = seen
        .iter()
        .filter(|s| s.path == "/api/42/envelope/")
        .collect();
    assert_eq!(envelopes.len(), 2);
    let saw = envelopes[0];
    assert_eq!(saw.method, "POST");
    let auth = saw.header("x-sentry-auth").expect("auth");
    assert!(auth.starts_with("Sentry sentry_version=7, "), "{auth}");
    assert!(auth.contains("sentry_key=publickey"), "{auth}");
    assert!(auth.contains("sentry_secret=s3cret"), "{auth}");
    assert!(auth.contains("sentry_client=twb-monitoring/"), "{auth}");
    assert!(
        saw.header("content-type")
            .unwrap_or_default()
            .starts_with("application/x-sentry-envelope")
    );

    let text = String::from_utf8_lossy(&saw.body).into_owned();
    let mut lines = text.split('\n');
    let header: Value = serde_json::from_str(lines.next().expect("header")).expect("header json");
    assert_eq!(header["dsn"], "https://publickey:s3cret@sentry.example/42");
    assert_eq!(header["sdk"]["name"], "twb-monitoring");
    assert!(header["sent_at"].as_str().is_some_and(|t| t.ends_with('Z')));
    let _item: Value = serde_json::from_str(lines.next().expect("item")).expect("item json");
    let event: Value = serde_json::from_str(lines.next().expect("payload")).expect("event json");
    assert!(event["event_id"].as_str().is_some_and(|t| is_hex(t, 32)));
    assert_eq!(event["timestamp"], "2026-03-04T10:00:00Z");
    assert_eq!(event["platform"], "rust");
    assert_eq!(event["level"], "warning");
    assert_eq!(event["environment"], "production");
    assert_eq!(event["release"], otel::app_version());
    assert_eq!(event["logentry"]["formatted"], "the database answered late");
    assert_eq!(event["exception"]["values"][0]["type"], "database");
    assert_eq!(event["extra"]["page"], "/reports");
    assert_eq!(event["tags"]["error_type"], "database");
    assert!(event.get("contexts").is_none());

    // The report captured inside the span has the trace ids.
    let text2 = String::from_utf8_lossy(&envelopes[1].body).into_owned();
    let event2: Value =
        serde_json::from_str(text2.split('\n').nth(2).expect("payload")).expect("event json");
    let trace_id = event2["contexts"]["trace"]["trace_id"]
        .as_str()
        .expect("trace id");
    let span_id = event2["contexts"]["trace"]["span_id"]
        .as_str()
        .expect("span id");
    assert!(is_hex(trace_id, 32));
    assert!(is_hex(span_id, 16));
    assert_eq!(app.read(sentry::pending_count).await, 0);

    // A 503 keeps the report; the next flush sends it.
    standin.set_mode("503");
    sentry::capture_error(&app.app, "api", "temporary failure", None, "error")
        .await
        .expect("capture");
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 0);
    let pending: (i64, i64) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*), coalesce(max(attempts), 0) FROM monitoring_errors
                 WHERE sent_at IS NULL AND given_up_at IS NULL",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(pending, (1, 1));
    standin.set_mode("ok");
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 1);

    // A 429 with Retry-After waits.
    standin.set_mode("429");
    standin.set_retry_after("5");
    sentry::capture_error(&app.app, "api", "slow down", None, "error")
        .await
        .expect("capture");
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 0);
    let before = standin.count("/api/42/envelope/");
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 0);
    assert_eq!(standin.count("/api/42/envelope/"), before);
    standin.set_mode("ok");
    app.set_now("2026-03-04T10:00:06Z");
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 1);

    // A 400 is not retried.
    standin.set_mode("400");
    sentry::capture_error(&app.app, "api", "bad report", None, "error")
        .await
        .expect("capture");
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 0);
    let count = standin.count("/api/42/envelope/");
    standin.set_mode("ok");
    app.set_now("2026-03-04T10:00:07Z");
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 0);
    assert_eq!(standin.count("/api/42/envelope/"), count);
    assert_eq!(app.read(sentry::pending_count).await, 0);
    let _ = admin;
    standin.assert_clean();
}

#[tokio::test]
async fn events_and_tables_feed_the_old_business_metrics() {
    let app = TestApp::new(vec![twb_monitoring::area(), source_area()]).await;
    let admin = app.admin().await;
    let standin = StandIn::start(&app, Some("Basic tok")).await;
    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://collector.example",
    )
    .await;
    set(&app, "otel_exporter_otlp_token", "tok").await;

    let emit_event = |name: &'static str, payload: Value| {
        let admin = admin.clone();
        async move {
            let reply = admin
                .post(
                    "/api/v1/test/emit",
                    json!({"name": name, "payload": payload}),
                )
                .await;
            assert_eq!(reply.status, 200, "{}", reply.json);
        }
    };
    emit_event("invoice.created", json!({"id": 1})).await;
    emit_event("report.generated", json!({"id": 2})).await;
    emit_event(
        "export.csv",
        json!({"duration_seconds": 1.5, "export_type": "csv"}),
    )
    .await;
    emit_event("client.created", json!({"id": 3})).await;

    // A webhook with one good and one failed delivery.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO webhooks (name, url, events, user_id, created_at, updated_at)
             VALUES ('Hook', 'https://hooks.example/x', '[\"invoice.paid\"]', ?1, ?2, ?2)",
            twb_core::rusqlite::params![admin.user_id, now],
        )?;
        let hook = tx.last_insert_rowid();
        for (status, error) in [("success", None::<&str>), ("failed", Some("HTTP 500"))] {
            tx.execute(
                "INSERT INTO webhook_deliveries
                 (webhook_id, event_type, payload, status, attempt_number, error_message,
                  started_at, completed_at, duration_ms)
                 VALUES (?1, 'invoice.paid', '{}', ?2, 1, ?3, ?4, ?4, 10)",
                twb_core::rusqlite::params![hook, status, error, now],
            )?;
        }
        Ok(())
    })
    .await;

    app.run_job("monitoring.export").await;
    standin.assert_clean();

    let rows = counter_rows(&app).await;
    let value = |name: &str, label_part: &str| -> i64 {
        rows.iter()
            .find(|(n, l, _)| n == name && l.contains(label_part))
            .map(|(_, _, v)| *v)
            .unwrap_or_else(|| panic!("no {name} with {label_part}: {rows:?}"))
    };
    assert_eq!(
        value(
            "timetracker.invoice.created",
            "\"environment\":\"production\""
        ),
        1
    );
    assert_eq!(
        value(
            "timetracker.report.generated",
            "\"environment\":\"production\""
        ),
        1
    );
    assert_eq!(
        value(
            "webhook.delivery.success",
            "\"event_type\":\"invoice.paid\""
        ),
        1
    );
    assert_eq!(
        value(
            "webhook.delivery.failure",
            "\"event_type\":\"invoice.paid\""
        ),
        1
    );

    let histograms = histogram_rows(&app).await;
    assert!(histograms.iter().any(|(name, labels, count)| {
        name == "timetracker.export.duration"
            && labels.contains("\"export_kind\":\"csv\"")
            && *count == 1
    }));

    // Running the job again changes nothing.
    app.run_job("monitoring.export").await;
    let rows = counter_rows(&app).await;
    assert_eq!(
        rows.iter()
            .find(|(n, l, _)| n == "timetracker.invoice.created" && l.contains("production"))
            .map(|(_, _, v)| *v),
        Some(1)
    );
    assert_eq!(
        rows.iter()
            .find(|(n, _, _)| n == "webhook.delivery.success")
            .map(|(_, _, v)| *v),
        Some(1)
    );
}

#[tokio::test]
async fn shutdown_flushes_metrics_spans_and_errors_and_reset_clears_samples() {
    let app = TestApp::new(vec![twb_monitoring::area()]).await;
    let _admin = app.admin().await;
    let standin = StandIn::start(&app, Some("Basic tok")).await;
    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://collector.example",
    )
    .await;
    set(&app, "otel_exporter_otlp_token", "tok").await;
    set(&app, "sentry_dsn", "https://publickey@sentry.example/42").await;

    otel::record_invoice_created(&app.app)
        .await
        .expect("metric");
    otel::business_span(
        &app.app,
        "invoice.create",
        None,
        serde_json::Map::new(),
        || async { Ok(()) },
    )
    .await
    .expect("span");
    sentry::capture_error(&app.app, "api", "flush me", None, "error")
        .await
        .expect("error");

    // A clean stop runs the stop hook, which sends now, whatever the interval says.
    app.app.shutdown().await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/metrics"), 1);
    assert_eq!(standin.count("/v1/traces"), 1);
    assert_eq!(standin.count("/api/42/envelope/"), 1);

    let count = |table: &'static str| {
        let app = &app;
        async move {
            app.read(move |r| {
                Ok(
                    r.query_row(&format!("SELECT count(*) FROM {table}"), [], |x| {
                        x.get::<_, i64>(0)
                    })?,
                )
            })
            .await
        }
    };
    assert!(count("monitoring_counters").await > 0);
    assert!(count("monitoring_spans").await > 0);
    assert_eq!(count("monitoring_errors").await, 1);

    twb_monitoring::reset_for_testing(&app.app)
        .await
        .expect("reset");
    assert_eq!(count("monitoring_counters").await, 0);
    assert_eq!(count("monitoring_histograms").await, 0);
    assert_eq!(count("monitoring_spans").await, 0);
    assert_eq!(count("monitoring_errors").await, 0);
}

#[tokio::test]
async fn an_unfinished_span_is_not_exported() {
    let app = TestApp::new(vec![twb_monitoring::area()]).await;
    let _admin = app.admin().await;
    let standin = StandIn::start(&app, Some("Basic tok")).await;
    set(
        &app,
        "otel_exporter_otlp_endpoint",
        "https://collector.example",
    )
    .await;
    set(&app, "otel_exporter_otlp_token", "tok").await;
    set(&app, "otel_metrics_export_interval_ms", "1000").await;

    // A span that is still running has no end time yet.
    app.write(|tx| {
        tx.execute(
            "INSERT INTO monitoring_spans
             (trace_id, span_id, parent_span_id, name, start_time, end_time, attributes)
             VALUES ('0123456789abcdef0123456789abcdef', '0123456789abcdef', NULL,
                     'in.flight', '2026-03-04T10:00:00Z', NULL, '{}')",
            [],
        )?;
        Ok(())
    })
    .await;

    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/metrics"), 1);
    assert_eq!(standin.count("/v1/traces"), 0);

    app.write(|tx| {
        tx.execute(
            "UPDATE monitoring_spans SET end_time = '2026-03-04T10:00:01Z' WHERE name = 'in.flight'",
            [],
        )?;
        Ok(())
    })
    .await;
    app.set_now("2026-03-04T10:00:02Z");
    app.run_job("monitoring.export").await;
    standin.assert_clean();
    assert_eq!(standin.count("/v1/traces"), 1);
    let saw = standin
        .seen()
        .into_iter()
        .find(|s| s.path == "/v1/traces")
        .expect("traces");
    let span = &saw.json()["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
    assert_eq!(span["name"], "in.flight");
    assert_eq!(span["startTimeUnixNano"], "1772618400000000000");
    assert_eq!(span["endTimeUnixNano"], "1772618401000000000");
}

#[tokio::test]
async fn sentry_samples_request_transactions_with_the_office_rate() {
    let app = TestApp::new(vec![twb_monitoring::area(), probes_area()]).await;
    let admin = app.admin().await;
    let standin = StandIn::start(&app, None).await;
    set(
        &app,
        "sentry_dsn",
        "https://publickey:s3cret@sentry.example/42",
    )
    .await;

    // Rate zero: no transaction for a request.
    set(&app, "sentry_traces_rate", "0").await;
    assert_eq!(admin.get("/api/v1/things/123").await.status, 200);
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 0);

    // Rate one: the request becomes one transaction in an envelope of item type transaction.
    set(&app, "sentry_traces_rate", "1").await;
    assert_eq!(admin.get("/api/v1/things/456").await.status, 200);
    assert_eq!(app.read(sentry::pending_count).await, 0);
    assert_eq!(sentry::flush(&app.app).await.expect("flush"), 1);
    standin.assert_clean();
    let saw = standin
        .seen()
        .into_iter()
        .find(|s| s.path == "/api/42/envelope/")
        .expect("envelope");
    let text = String::from_utf8_lossy(&saw.body).into_owned();
    let mut lines = text.split('\n');
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert!(header["event_id"].is_string(), "{header}");
    let item: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(item["type"], "transaction");
    let payload: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(payload["type"], "transaction");
    assert_eq!(payload["transaction"], "GET /api/v1/things/{id}");
    assert_eq!(payload["transaction_info"]["source"], "route");
    assert_eq!(payload["contexts"]["trace"]["op"], "http.server");
    assert_eq!(payload["tags"]["http.method"], "GET");
    assert_eq!(payload["tags"]["http.route"], "/api/v1/things/{id}");
    assert_eq!(payload["tags"]["http.status_code"], "200");
    assert!(payload["start_timestamp"].is_number());
    assert!(payload["timestamp"].is_number());
    assert!(!text.contains("/things/456"), "no person path id: {text}");
    assert!(!text.contains(&admin.username), "no person name: {text}");
}
