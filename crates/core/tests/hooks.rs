//! The hooks of the registry: after a request, after a server error, after an outside call,
//! headers of a reply and a clean stop. A hook that fails or is slow never changes or holds up
//! the reply.

use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use twb_core::axum::Router;
use twb_core::axum::http::{Method, StatusCode};
use twb_core::axum::routing::get;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::{
    Area, Ctx, Error, HookFuture, Hooks, Json, Need, OutsideCall, RequestInfo, Result, ServerError,
    Setting, Tx, http,
};

async fn item(c: Ctx) -> Result<Json<Value>> {
    let id: String = c.path.rsplit('/').next().unwrap_or("").to_owned();
    Ok(Json(json!({"id": id})))
}

async fn boom() -> Result<Json<Value>> {
    Err(Error::internal("inner detail that is only in the log"))
}

async fn missing() -> Result<Json<Value>> {
    Err(Error::not_found("Nothing here."))
}

// ---------------------------------------------------------------- after a request

static AFTER: LazyLock<Mutex<Vec<(RequestInfo, String)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static HEADERS_ON: AtomicBool = AtomicBool::new(true);

fn after_hook(_app: &twb_core::App, info: RequestInfo) -> HookFuture {
    let route = info.route.clone();
    AFTER.lock().unwrap().push((info, route));
    Box::pin(async { Ok(()) })
}

fn headers_hook(_app: &twb_core::App, _info: &RequestInfo) -> Vec<(String, String)> {
    if HEADERS_ON.load(Ordering::Relaxed) {
        vec![("x-probe".to_owned(), "yes".to_owned())]
    } else {
        Vec::new()
    }
}

fn request_area() -> Area {
    Area::new("probe")
        .routes(|r| {
            r.get("/api/v1/probe/items/{id}", Need::signed_in(), item)
                .get("/api/v1/probe/boom", Need::signed_in(), boom)
                .get("/api/v1/probe/missing", Need::signed_in(), missing)
        })
        .hooks(Hooks {
            after_request: Some(after_hook),
            reply_headers: Some(headers_hook),
            ..Hooks::default()
        })
}

#[tokio::test]
async fn every_reply_gets_the_hook_route_pattern_status_time_and_headers() {
    AFTER.lock().unwrap().clear();
    let app = TestApp::new(vec![request_area()]).await;
    let admin = app.admin().await;
    let reply = admin
        .send(
            Method::POST,
            "/api/v1/probe/items/42?secret=query",
            "application/json",
            b"{\"body\":\"not-for-the-hook\"}".to_vec(),
        )
        .await;
    // The wrong method is still a reply of the router, with its status.
    assert_eq!(reply.status, 405, "{}", reply.json);
    assert_eq!(
        reply.headers.get("x-probe").and_then(|v| v.to_str().ok()),
        Some("yes")
    );
    let got = admin.get("/api/v1/probe/items/42?secret=query").await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert_eq!(got.json["id"], "42");
    let after = AFTER.lock().unwrap().clone();
    assert_eq!(after.len(), 2, "{after:?}");
    let (info, route) = &after[1];
    assert_eq!(info.method, "GET");
    assert_eq!(route, "/api/v1/probe/items/{id}");
    assert_eq!(info.status, 200);
    assert!(info.duration_seconds >= 0.0);
    let written = format!("{info:?}");
    for secret in ["/items/42", "secret=query", "not-for-the-hook"] {
        assert!(!written.contains(secret), "{secret} leaked: {written}");
    }
    // The reply headers hook can give none.
    HEADERS_ON.store(false, Ordering::Relaxed);
    assert!(
        !admin
            .get("/api/v1/probe/items/1")
            .await
            .headers
            .contains_key("x-probe")
    );
    HEADERS_ON.store(true, Ordering::Relaxed);
}

// ---------------------------------------------------------------- after a server error

static ERRORS: LazyLock<Mutex<Vec<(RequestInfo, ServerError)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn error_hook(_app: &twb_core::App, info: RequestInfo, error: ServerError) -> HookFuture {
    ERRORS.lock().unwrap().push((info, error));
    Box::pin(async { Ok(()) })
}

#[tokio::test]
async fn an_unhandled_server_error_goes_to_the_error_hook_and_a_client_error_does_not() {
    ERRORS.lock().unwrap().clear();
    let area = Area::new("probe")
        .routes(|r| {
            r.get("/api/v1/probe/boom", Need::signed_in(), boom).get(
                "/api/v1/probe/missing",
                Need::signed_in(),
                missing,
            )
        })
        .hooks(Hooks {
            server_error: Some(error_hook),
            ..Hooks::default()
        });
    let app = TestApp::new(vec![area]).await;
    let admin = app.admin().await;
    assert_eq!(admin.get("/api/v1/probe/missing").await.status, 404);
    let reply = admin.get("/api/v1/probe/boom").await;
    assert_eq!(reply.status, 500, "{}", reply.json);
    let errors = ERRORS.lock().unwrap();
    assert_eq!(errors.len(), 1, "{errors:?}");
    let (info, error) = &errors[0];
    assert_eq!(
        (info.method.as_str(), info.route.as_str()),
        ("GET", "/api/v1/probe/boom")
    );
    assert_eq!((info.status, error.status), (500, 500));
    assert_eq!(error.code, "internal");
    assert!(!error.message.contains("inner detail"), "{}", error.message);
}

// ---------------------------------------------------------------- after an outside call

static CALLS: LazyLock<Mutex<Vec<OutsideCall>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn outside_hook(_app: &twb_core::App, call: OutsideCall) -> HookFuture {
    CALLS.lock().unwrap().push(call);
    Box::pin(async { Ok(()) })
}

#[tokio::test]
async fn every_outside_call_gets_the_host_the_outcome_and_the_time() {
    CALLS.lock().unwrap().clear();
    let area = || {
        Area::new("probe").hooks(Hooks {
            outside_call: Some(outside_hook),
            ..Hooks::default()
        })
    };
    // Without a stand-in server a private address is refused, and still counts as a call.
    let plain = TestApp::new(vec![area()]).await;
    assert_eq!(
        plain
            .app
            .send(http::Request::get("http://127.0.0.1:1/secret?token=secret"))
            .await
            .unwrap_err()
            .code,
        "private_address"
    );
    let app = TestApp::new(vec![area()]).await;
    let router = Router::new()
        .route("/v1/hello", get(|| async { Json(json!({"ok": true})) }))
        .route("/v1/bad", get(|| async { StatusCode::SERVICE_UNAVAILABLE }));
    app.stand_in(router).await;

    let ok = app
        .app
        .send(http::Request::get(
            "https://api.example.com/v1/hello?token=secret",
        ))
        .await
        .expect("reply");
    assert_eq!(ok.status, 200);
    let bad = app
        .app
        .send(http::Request::get("https://api.example.com/v1/bad"))
        .await
        .expect("reply");
    assert_eq!(bad.status, 503);
    plain.wait_for_hooks().await;
    app.wait_for_hooks().await;
    let calls = CALLS.lock().unwrap();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(
        (calls[0].host.as_str(), calls[0].outcome, calls[0].status),
        ("127.0.0.1", "error", None)
    );
    assert_eq!(
        (calls[1].host.as_str(), calls[1].outcome, calls[1].status),
        ("api.example.com", "ok", Some(200))
    );
    assert!(calls[1].duration_seconds >= 0.0);
    assert_eq!(
        (calls[2].host.as_str(), calls[2].outcome, calls[2].status),
        ("api.example.com", "http_error", Some(503))
    );
    let written = format!("{calls:?}");
    for secret in ["secret", "token", "/v1/hello", "/v1/bad"] {
        assert!(!written.contains(secret), "{secret} leaked: {written}");
    }
}

// ---------------------------------------------------------------- a hook that fails or is slow

static FAIL: AtomicBool = AtomicBool::new(true);
static SLOW: AtomicBool = AtomicBool::new(false);
static SLOW_AFTER: LazyLock<Mutex<Vec<RequestInfo>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn flaky_hook(_app: &twb_core::App, info: RequestInfo) -> HookFuture {
    if FAIL.load(Ordering::Relaxed) {
        return Box::pin(async { Err(Error::internal("the hook failed")) });
    }
    Box::pin(async move {
        if SLOW.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        SLOW_AFTER.lock().unwrap().push(info);
        Ok(())
    })
}

fn flaky_error_hook(_app: &twb_core::App, _info: RequestInfo, _error: ServerError) -> HookFuture {
    Box::pin(async { Err(Error::internal("the error hook failed")) })
}

fn bad_headers_hook(_app: &twb_core::App, _info: &RequestInfo) -> Vec<(String, String)> {
    panic!("a headers hook that fails")
}

#[tokio::test]
async fn a_hook_that_fails_or_is_slow_never_changes_or_holds_up_the_reply() {
    SLOW_AFTER.lock().unwrap().clear();
    FAIL.store(true, Ordering::Relaxed);
    SLOW.store(false, Ordering::Relaxed);
    let area = Area::new("probe")
        .routes(|r| {
            r.get("/api/v1/probe/items/{id}", Need::signed_in(), item)
                .get("/api/v1/probe/boom", Need::signed_in(), boom)
        })
        .hooks(Hooks {
            after_request: Some(flaky_hook),
            server_error: Some(flaky_error_hook),
            reply_headers: Some(bad_headers_hook),
            ..Hooks::default()
        });
    let app = TestApp::new(vec![area]).await;
    let admin = app.admin().await;
    let reply = admin.get("/api/v1/probe/items/7").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["id"], "7");
    let failed = admin.get("/api/v1/probe/boom").await;
    assert_eq!(failed.status, 500, "{}", failed.json);
    assert_eq!(failed.json["code"], "internal");
    assert!(SLOW_AFTER.lock().unwrap().is_empty());

    // A slow hook: the reply comes back at once, the hook runs afterwards.
    FAIL.store(false, Ordering::Relaxed);
    SLOW.store(true, Ordering::Relaxed);
    let started = Instant::now();
    let fast = admin
        .send_without_waiting(Method::GET, "/api/v1/probe/items/8", "", Vec::new())
        .await;
    let waited = started.elapsed();
    assert_eq!(fast.status, 200, "{}", fast.json);
    assert!(
        waited < Duration::from_millis(250),
        "the slow hook held up the reply: {waited:?}"
    );
    app.wait_for_hooks().await;
    assert_eq!(SLOW_AFTER.lock().unwrap().len(), 1);
    SLOW.store(false, Ordering::Relaxed);
}

// ---------------------------------------------------------------- a clean stop

static STOPPED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn stop_hook(_app: &twb_core::App) -> HookFuture {
    STOPPED.lock().unwrap().push("stopped".to_owned());
    Box::pin(async { Ok(()) })
}

#[tokio::test]
async fn a_clean_stop_runs_the_stop_hook_once() {
    STOPPED.lock().unwrap().clear();
    let area = Area::new("probe").hooks(Hooks {
        stop: Some(stop_hook),
        ..Hooks::default()
    });
    let app = TestApp::new(vec![area]).await;
    app.app.shutdown().await;
    assert_eq!(*STOPPED.lock().unwrap(), ["stopped"]);
    app.app.shutdown().await;
    assert_eq!(STOPPED.lock().unwrap().len(), 1);
}

// ---------------------------------------------------------------- settings changed

static CHANGED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn changed_hook(_tx: &Tx, key: &str) {
    CHANGED.lock().unwrap().push(key.to_owned());
}

#[tokio::test]
async fn the_settings_hook_hears_the_open_and_each_changed_setting() {
    CHANGED.lock().unwrap().clear();
    let area = Area::new("probe")
        .settings(&[Setting::int("probe_ms", "0", "Probe limit")])
        .hooks(Hooks {
            settings_changed: Some(changed_hook),
            ..Hooks::default()
        });
    let app = TestApp::new(vec![area]).await;
    assert!(CHANGED.lock().unwrap().iter().any(|key| key.is_empty()));
    app.write(|tx| tx.set_setting("probe_ms", "5")).await;
    assert!(CHANGED.lock().unwrap().iter().any(|key| key == "probe_ms"));
}

// ---------------------------------------------------------------- registration

#[test]
fn hooks_are_declared_by_one_area_only() {
    let hooks = || Hooks {
        stop: Some(stop_hook),
        ..Hooks::default()
    };
    assert!(twb_core::describe::describe(vec![Area::new("a").hooks(hooks())]).is_ok());
    assert!(
        twb_core::describe::describe(vec![
            Area::new("a").hooks(hooks()),
            Area::new("b").hooks(Hooks {
                after_request: Some(after_hook),
                ..Hooks::default()
            }),
        ])
        .is_err()
    );
    assert!(twb_core::describe::describe(vec![Area::new("a").hooks(Hooks::default())]).is_err());
}
