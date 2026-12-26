//! The slow query log, the slow request log and the query count of one request. The values of
//! bound parameters never appear in a log line.

use std::io;
use std::sync::{Arc, LazyLock, Mutex, Once};
use std::time::Duration;

use tracing_subscriber::fmt::MakeWriter;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::{Area, Ctx, Json, Need, Result};

static LOGS: LazyLock<Arc<Mutex<Vec<u8>>>> = LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));
// The log capture and the performance settings are one per process: run the two tests one after the other.
static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Shared(Arc<Mutex<Vec<u8>>>);

struct BufferWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for BufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Shared {
    type Writer = BufferWriter;

    fn make_writer(&'a self) -> BufferWriter {
        BufferWriter(self.0.clone())
    }
}

fn init_logs() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(Shared(LOGS.clone()))
            .finish();
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

fn take_logs() -> String {
    let mut logs = LOGS.lock().unwrap();
    let text = String::from_utf8_lossy(&logs).into_owned();
    logs.clear();
    text
}

async fn slow(c: Ctx) -> Result<Json<Value>> {
    tokio::time::sleep(Duration::from_millis(40)).await;
    // One query, so that the slow request log can show the count.
    c.read(|r| {
        let one: i64 = r.query_row("SELECT 1", [], |x| x.get(0))?;
        Ok(one)
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

#[tokio::test]
async fn a_slow_query_is_logged_with_its_sql_text_only_and_never_its_values() {
    let _guard = TEST_LOCK.lock().await;
    init_logs();
    let app = TestApp::new(vec![]).await;
    take_logs();

    // Off by default: nothing is logged.
    app.read(|r| {
        let _: i64 = r.query_row(
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < ?1) SELECT count(*) FROM c",
            [200_000i64],
            |x| x.get(0),
        )?;
        Ok(())
    })
    .await;
    assert!(!take_logs().contains("slow query"));

    app.write(|tx| tx.set_setting("slow_query_log_ms", "1"))
        .await;
    app.read(|r| {
        let _: i64 = r.query_row(
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < ?1) SELECT count(*) FROM c",
            [200_000i64],
            |x| x.get(0),
        )?;
        Ok(())
    })
    .await;
    let logs = take_logs();
    assert!(logs.contains("slow query ("), "{logs}");
    assert!(logs.contains("WITH RECURSIVE c(x)"), "{logs}");
    assert!(logs.contains("x < ?1"), "{logs}");
    assert!(!logs.contains("200000"), "a bound value was logged: {logs}");

    // A limit that the query does not reach logs nothing.
    app.write(|tx| tx.set_setting("slow_query_log_ms", "60000"))
        .await;
    app.read(|r| {
        let _: i64 = r.query_row("SELECT 1", [], |x| x.get(0))?;
        Ok(())
    })
    .await;
    assert!(!take_logs().contains("slow query"));
}

#[tokio::test]
async fn a_slow_request_is_logged_with_its_route_pattern_and_query_count() {
    let _guard = TEST_LOCK.lock().await;
    init_logs();
    let area =
        Area::new("probe").routes(|r| r.get("/api/v1/probe/slow/{id}", Need::signed_in(), slow));
    let app = TestApp::new(vec![area]).await;
    let admin = app.admin().await;

    app.write(|tx| {
        tx.set_setting("slow_request_log_ms", "1")?;
        tx.set_setting("perf_query_profile", "true")
    })
    .await;
    take_logs();
    let reply = admin.get("/api/v1/probe/slow/42?secret=query").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let logs = take_logs();
    assert!(
        logs.contains("slow_request method=GET route=/api/v1/probe/slow/{id}"),
        "{logs}"
    );
    assert!(logs.contains("status=200"), "{logs}");
    assert!(logs.contains("query_count=1"), "{logs}");
    for secret in ["42", "secret=query"] {
        assert!(!logs.contains(secret), "{secret} leaked: {logs}");
    }

    // Without the profile setting the count is not in the line.
    app.write(|tx| tx.set_setting("perf_query_profile", "false"))
        .await;
    take_logs();
    admin.get("/api/v1/probe/slow/7").await;
    let logs = take_logs();
    assert!(
        logs.contains("slow_request method=GET route=/api/v1/probe/slow/{id}"),
        "{logs}"
    );
    assert!(!logs.contains("query_count="), "{logs}");
}
