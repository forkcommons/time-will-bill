//! `TestApp`: the whole program on a temporary database, asked through the real routes.
//!
//! ```ignore
//! let app = TestApp::new(vec![twb_goals::area()]).await;
//! let ann = app.member().await;
//! let reply = ann.post("/api/v1/weekly-goals", json!({"target_hours": 40})).await;
//! assert_eq!(reply.status, 201, "{}", reply.json);
//! ```
//! The clock starts at 2026-03-04T10:00:00Z (a Wednesday), the office is in UTC and uses EUR.
//! Listeners have run when a request returns. Failures here panic: this is test code.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request};
use serde_json::Value;
use tower::ServiceExt;

use crate::app::{App, Options, Sink};
use crate::auth;
use crate::db::{Reader, Tx};
use crate::error::Result;
use crate::mail::Mail;
use crate::registry::Area;
use crate::time::{Clock, Instant};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "twb-test-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            auth::random_token()
                .replace(['-', '_'], "x")
                .get(..6)
                .unwrap_or("x")
        ));
        std::fs::create_dir_all(&path).expect("temporary folder");
        TempDir(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct TestApp {
    pub app: App,
    router: axum::Router,
    sink: Sink,
    people: AtomicU32,
    // Last, so that the database is closed before the folder goes.
    _dir: TempDir,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        // Windows cannot remove a database file that is still open.
        self.app.close_database();
    }
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    /// `Null` when the body is not JSON.
    pub json: Value,
    pub body: Vec<u8>,
    pub headers: axum::http::HeaderMap,
}

impl Reply {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// One person (or nobody) in front of the program.
#[derive(Clone)]
pub struct Client {
    app: App,
    router: axum::Router,
    pub user_id: i64,
    pub username: String,
    headers: Vec<(&'static str, String)>,
}

impl Client {
    /// Another header on every request of this client.
    pub fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Client {
        self.headers.push((name, value.into()));
        self
    }

    /// A header is left out, such as `x-twb`.
    pub fn without_header(mut self, name: &str) -> Client {
        self.headers.retain(|(n, _)| *n != name);
        self
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Reply {
        let reply = self.send_inner(method, path, content_type, body).await;
        self.app.wait_for_hooks().await;
        reply
    }

    /// The same, without waiting for the hooks that run after the reply (to time a slow hook).
    pub async fn send_without_waiting(
        &self,
        method: Method,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Reply {
        self.send_inner(method, path, content_type, body).await
    }

    async fn send_inner(
        &self,
        method: Method,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Reply {
        let chosen_host = self
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("host"));
        let mut builder = Request::builder().method(method).uri(path);
        if !chosen_host {
            builder = builder.header("host", "localhost");
        }
        let mut request = builder;
        for (name, value) in &self.headers {
            request = request.header(*name, value);
        }
        if !content_type.is_empty() {
            request = request.header("content-type", content_type);
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::from(body)).expect("request"))
            .await
            .expect("the router always replies");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let streaming = headers
            .get("content-type")
            .is_some_and(|v| v.as_bytes().starts_with(b"text/event-stream"));
        let body = if streaming {
            Vec::new()
        } else {
            to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("body")
                .to_vec()
        };
        crate::events::dispatch(&self.app).await.expect("events");
        Reply {
            status,
            json: serde_json::from_slice(&body).unwrap_or(Value::Null),
            body,
            headers,
        }
    }

    /// The body of a reply that does not end, such as `/api/v1/live`, to be read piece by piece.
    pub async fn stream(&self, path: &str) -> axum::body::BodyDataStream {
        let mut request = Request::builder().uri(path).header("host", "localhost");
        for (name, value) in &self.headers {
            request = request.header(*name, value);
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::empty()).expect("request"))
            .await
            .expect("reply");
        assert_eq!(response.status().as_u16(), 200);
        response.into_body().into_data_stream()
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.send(Method::GET, path, "", Vec::new()).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Reply {
        self.send(
            Method::POST,
            path,
            "application/json",
            body.to_string().into_bytes(),
        )
        .await
    }

    pub async fn put(&self, path: &str, body: Value) -> Reply {
        self.send(
            Method::PUT,
            path,
            "application/json",
            body.to_string().into_bytes(),
        )
        .await
    }

    pub async fn patch(&self, path: &str, body: Value) -> Reply {
        self.send(
            Method::PATCH,
            path,
            "application/json",
            body.to_string().into_bytes(),
        )
        .await
    }

    pub async fn delete(&self, path: &str) -> Reply {
        self.send(Method::DELETE, path, "", Vec::new()).await
    }
}

impl TestApp {
    pub async fn new(areas: Vec<Area>) -> TestApp {
        let dir = TempDir::new();
        let clock = Clock::default();
        clock.set(Instant::parse("2026-03-04T10:00:00Z").expect("instant"));
        let options = Options {
            data_dir: dir.0.clone(),
            trusted_proxies: Vec::new(),
        };
        let app = App::open_with_clock(options, areas, clock)
            .await
            .expect("open the test program");
        app.write(|tx| {
            tx.set_setting("timezone", "UTC")?;
            tx.set_setting("company_name", "Test Office")
        })
        .await
        .expect("settings");
        let sink: Sink = Arc::new(Mutex::new(Vec::new()));
        app.set_mail_sink(sink.clone());
        TestApp {
            router: app.router(),
            app,
            sink,
            people: AtomicU32::new(0),
            _dir: dir,
        }
    }

    async fn person(&self, role: String, permissions: Vec<String>, kind: &str) -> Client {
        let n = self.people.fetch_add(1, Ordering::Relaxed) + 1;
        let username = format!("{kind}{n}");
        let name = username.clone();
        let (user_id, token) = self
            .app
            .write(move |tx| {
                let now = tx.now();
                let old_role = if role == "admin" { "admin" } else { "user" };
                tx.execute(
                    "INSERT INTO users (username, email, role, created_at) VALUES (?1, ?2, ?3, ?4)",
                    (&name, format!("{name}@example.test"), old_role, now),
                )?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT OR IGNORE INTO roles (name, created_at, updated_at) VALUES (?1, ?2, ?2)",
                    (&role, now),
                )?;
                for permission in &permissions {
                    let added = tx.execute(
                        "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at)
                         SELECT r.id, p.id, ?3 FROM roles r, permissions p WHERE r.name = ?1 AND p.name = ?2",
                        (&role, permission, now),
                    )?;
                    assert!(added == 1, "there is no permission {permission}");
                }
                tx.execute(
                    "INSERT INTO user_roles (user_id, role_id, assigned_at) SELECT ?1, id, ?3 FROM roles WHERE name = ?2",
                    (id, &role, now),
                )?;
                Ok((id, auth::create_session(tx, id, true)?))
            })
            .await
            .expect("make a test person");
        Client {
            app: self.app.clone(),
            router: self.router.clone(),
            user_id,
            username,
            headers: vec![
                ("cookie", format!("{}={token}", auth::SESSION_COOKIE)),
                ("x-twb", "1".to_owned()),
            ],
        }
    }

    /// The code that the first setup needs.
    pub fn setup_code(&self) -> String {
        self.app.setup_code().to_owned()
    }

    pub async fn admin(&self) -> Client {
        self.person("admin".into(), Vec::new(), "admin").await
    }

    pub async fn manager(&self) -> Client {
        self.person("manager".into(), Vec::new(), "manager").await
    }

    /// A person with the role "user": own things only, no prices.
    pub async fn member(&self) -> Client {
        self.person("user".into(), Vec::new(), "member").await
    }

    /// A person with one of the other roles of the program ("viewer", "subcontractor").
    pub async fn role(&self, name: &str) -> Client {
        self.person(name.to_owned(), Vec::new(), name).await
    }

    /// A person with a custom role that has exactly these permissions.
    pub async fn with_permissions(&self, permissions: &[&str]) -> Client {
        let role = format!("custom{}", self.people.load(Ordering::Relaxed) + 1);
        self.person(
            role,
            permissions.iter().map(|p| p.to_string()).collect(),
            "custom",
        )
        .await
    }

    /// Nobody: no cookie.
    pub fn anonymous(&self) -> Client {
        Client {
            app: self.app.clone(),
            router: self.router.clone(),
            user_id: 0,
            username: String::new(),
            headers: vec![("x-twb", "1".to_owned())],
        }
    }

    /// The same person through an API key with these scopes.
    pub async fn api_key(&self, client: &Client, scopes: &'static [&'static str]) -> Client {
        let user_id = client.user_id;
        let (_, token) = self
            .app
            .write(move |tx| auth::create_api_token(tx, user_id, "test key", scopes, None))
            .await
            .expect("make a test key");
        let mut key = self
            .anonymous()
            .with_header("authorization", format!("Bearer {token}"))
            .without_header("x-twb");
        key.user_id = user_id;
        key
    }

    pub fn set_now(&self, instant: &str) {
        self.app
            .clock()
            .set(Instant::parse(instant).expect("instant"));
    }

    pub async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Reader) -> Result<T> + Send + 'static,
    ) -> T {
        self.app.read(f).await.expect("read")
    }

    /// For test data that no route of the area makes.
    pub async fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Tx) -> Result<T> + Send + 'static,
    ) -> T {
        self.app.write(f).await.expect("write")
    }

    /// All events so far: name and payload.
    pub async fn events(&self) -> Vec<(String, Value)> {
        self.read(|r| {
            let mut q = r.prepare("SELECT name, payload FROM core_events ORDER BY id")?;
            let rows = q.query_map([], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for row in rows {
                let (name, payload) = row?;
                out.push((name, serde_json::from_str(&payload)?));
            }
            Ok(out)
        })
        .await
    }

    /// Sends the mail queue into the test sink and gives all mails so far.
    pub async fn mails(&self) -> Vec<Mail> {
        crate::mail::send_queue(&self.app)
            .await
            .expect("send the queue");
        self.sink.lock().expect("sink").clone()
    }

    pub async fn run_job(&self, name: &str) {
        crate::jobs::run_job(&self.app, name).await.expect("job");
        crate::events::dispatch(&self.app).await.expect("events");
        self.app.wait_for_hooks().await;
    }

    /// Waits until the hooks that run after replies have finished.
    pub async fn wait_for_hooks(&self) {
        self.app.wait_for_hooks().await;
    }

    /// Starts a server that plays every other program: all calls of `app.send` go to it, with their path.
    pub async fn stand_in(&self, router: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("free port");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        self.app.set_stand_in(url.clone());
        url
    }
}
