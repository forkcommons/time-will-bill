//! `core::http` against two stand-in servers: redirects per call, what crosses to another server
//! and the reply limit.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Redirect};
use axum::routing::any;
use twb_core::http::{ClientCertificate, Redirects, Request};
use twb_core::testing::TestApp;

#[derive(Debug, Clone)]
struct Seen {
    path: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

type Log = Arc<Mutex<Vec<Seen>>>;

async fn record(log: Log, path: String, method: Method, headers: HeaderMap, body: Bytes) -> String {
    let headers = headers
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_owned(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    log.lock().expect("log").push(Seen {
        path,
        method: method.to_string(),
        headers,
        body: body.to_vec(),
    });
    "ok".to_owned()
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("free port");
    let addr = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    format!("http://{addr}")
}

fn seen_header(seen: &Seen, name: &str) -> Option<String> {
    seen.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
}

fn server(log: Log) -> Router {
    Router::new().route(
        "/{*path}",
        any(
            move |method: Method, uri: axum::http::Uri, headers: HeaderMap, body: Bytes| {
                let log = log.clone();
                async move { record(log, uri.path().to_owned(), method, headers, body).await }
            },
        ),
    )
}

async fn app_with_private_allowed() -> TestApp {
    let app = TestApp::new(vec![]).await;
    app.app
        .write(|tx| tx.set_setting("allow_private_addresses", "true"))
        .await
        .expect("allow private addresses");
    app
}

#[tokio::test]
async fn a_redirect_to_another_port_drops_the_sign_in_headers_cookies_and_body() {
    let app = app_with_private_allowed().await;
    let log_b: Log = Arc::default();
    let b = serve(server(log_b.clone())).await;
    let target = format!("{b}/target");
    let to_b = target.clone();
    let router_a = Router::new().route(
        "/start",
        any(move || {
            let to_b = to_b.clone();
            async move { Redirect::temporary(&to_b) }
        }),
    );
    let a = serve(router_a).await;
    let reply = app
        .app
        .send(
            Request::post(format!("{a}/start"))
                .header("Authorization", "Bearer secret")
                .header("Cookie", "session=abc")
                .header("Accept", "application/json")
                .body("text/plain", "private body"),
        )
        .await
        .expect("redirect followed");
    assert_eq!((reply.status, reply.text().as_str()), (200, "ok"));
    let seen = log_b.lock().expect("log").clone();
    assert_eq!(seen.len(), 1, "the other server got one call");
    assert_eq!(seen[0].path, "/target");
    assert_eq!(seen[0].method, "GET");
    assert!(seen[0].body.is_empty(), "the body must not cross");
    assert_eq!(seen_header(&seen[0], "authorization"), None);
    assert_eq!(seen_header(&seen[0], "cookie"), None);
    assert_eq!(seen_header(&seen[0], "content-type"), None);
    assert_eq!(
        seen_header(&seen[0], "accept").as_deref(),
        Some("application/json"),
        "other headers stay"
    );
}

#[tokio::test]
async fn a_redirect_to_another_host_drops_the_sign_in_headers_cookies_and_body() {
    let app = app_with_private_allowed().await;
    let log_b: Log = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("free port");
    let port = listener.local_addr().expect("address").port();
    let router = server(log_b.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    let target = format!("http://localhost:{port}/target");
    let to_b = target.clone();
    let router_a = Router::new().route(
        "/start",
        any(move || {
            let to_b = to_b.clone();
            async move { Redirect::temporary(&to_b) }
        }),
    );
    let a = serve(router_a).await;
    let reply = app
        .app
        .send(
            Request::post(format!("{a}/start"))
                .header("Authorization", "Bearer secret")
                .header("Cookie", "session=abc")
                .body("text/plain", "private body"),
        )
        .await
        .expect("redirect followed");
    assert_eq!((reply.status, reply.text().as_str()), (200, "ok"));
    let seen = log_b.lock().expect("log").clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].body.is_empty(),
        "the body must not cross a host change"
    );
    assert_eq!(seen_header(&seen[0], "authorization"), None);
    assert_eq!(seen_header(&seen[0], "cookie"), None);
}

#[tokio::test]
async fn a_redirect_on_the_same_server_keeps_the_body_on_307() {
    let app = app_with_private_allowed().await;
    let log: Log = Arc::default();
    let log_route = log.clone();
    let router = Router::new()
        .route("/start", any(|| async { Redirect::temporary("/target") }))
        .route(
            "/target",
            any(
                move |method: Method, uri: axum::http::Uri, headers: HeaderMap, body: Bytes| {
                    let log = log_route.clone();
                    async move { record(log, uri.path().to_owned(), method, headers, body).await }
                },
            ),
        );
    let a = serve(router).await;
    let reply = app
        .app
        .send(
            Request::post(format!("{a}/start"))
                .header("Authorization", "Bearer secret")
                .body("text/plain", "same body"),
        )
        .await
        .expect("redirect followed");
    assert_eq!(reply.status, 200);
    let seen = log.lock().expect("log").clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].path, "/target");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].body, b"same body");
    assert_eq!(
        seen_header(&seen[0], "authorization").as_deref(),
        Some("Bearer secret")
    );
}

#[tokio::test]
async fn redirects_none_returns_the_redirect_reply_and_at_most_one_stops_after_one() {
    let app = app_with_private_allowed().await;
    let log: Log = Arc::default();
    let log_route = log.clone();
    let router = Router::new()
        .route("/one", any(|| async { Redirect::temporary("/two") }))
        .route("/two", any(|| async { Redirect::temporary("/three") }))
        .route(
            "/three",
            any(
                move |method: Method, uri: axum::http::Uri, headers: HeaderMap, body: Bytes| {
                    let log = log_route.clone();
                    async move { record(log, uri.path().to_owned(), method, headers, body).await }
                },
            ),
        );
    let a = serve(router).await;
    let none = app
        .app
        .send(Request::get(format!("{a}/one")).redirects(Redirects::None))
        .await
        .expect("no follow");
    assert_eq!(none.status, 307);
    assert!(log.lock().expect("log").is_empty());

    let one = app
        .app
        .send(Request::get(format!("{a}/one")).redirects(Redirects::AtMost(1)))
        .await
        .expect("one step");
    assert_eq!(one.status, 307, "the second redirect comes back");
    assert!(log.lock().expect("log").is_empty());

    let two = app
        .app
        .send(Request::get(format!("{a}/one")).redirects(Redirects::AtMost(2)))
        .await
        .expect("two steps");
    assert_eq!((two.status, two.text().as_str()), (200, "ok"));
    let seen = log.lock().expect("log").clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].path, "/three");
}

#[tokio::test]
async fn a_reply_over_the_limit_of_the_call_is_refused() {
    let app = app_with_private_allowed().await;
    let router = Router::new().route(
        "/big",
        any(|| async { (StatusCode::OK, "x".repeat(100)).into_response() }),
    );
    let a = serve(router).await;
    let refused = app
        .app
        .send(Request::get(format!("{a}/big")).max_reply(10))
        .await
        .expect_err("too large");
    assert_eq!(refused.code, "outside_too_large");
    let allowed = app
        .app
        .send(Request::get(format!("{a}/big")).max_reply(100))
        .await
        .expect("fits");
    assert_eq!(allowed.body.len(), 100);
}

#[tokio::test]
async fn a_client_certificate_can_be_attached_to_a_call() {
    let app = app_with_private_allowed().await;
    let log: Log = Arc::default();
    let a = serve(server(log)).await;
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../areas/sso/tests/data");
    let cert_path = data.join("test_cert.pem");
    let key_path = data.join("test_key.pem");
    let cert_path = cert_path.to_str().expect("path");
    let key_path = key_path.to_str().expect("path");
    let certificate = ClientCertificate::from_files(cert_path, key_path)
        .expect("read the certificate")
        .expect("certificate and key are files");
    let reply = app
        .app
        .send(Request::get(format!("{a}/x")).client_certificate(certificate))
        .await
        .expect("send with the certificate");
    assert_eq!(reply.status, 200);
    assert!(
        ClientCertificate::from_files(cert_path, "/no/such/key.pem")
            .expect("read")
            .is_none(),
        "a missing key file sends without a certificate as before"
    );
}
