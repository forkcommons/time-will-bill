//! Slow query log, slow request log and query counting per request.
//!
//! The switches are office settings: `slow_query_log_ms` (0 = off), `slow_request_log_ms`
//! (0 = off) and `perf_query_profile` (count the SQL statements of a request for the slow
//! request log). The values of bound parameters are never logged: only the SQL text.

use std::cell::RefCell;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use rusqlite::Connection;
use rusqlite::trace::{TraceEvent, TraceEventCodes};

use crate::db::Reader;
use crate::error::Result;

pub const SLOW_QUERY_KEY: &str = "slow_query_log_ms";
pub const SLOW_REQUEST_KEY: &str = "slow_request_log_ms";
pub const QUERY_PROFILE_KEY: &str = "perf_query_profile";

static SLOW_QUERY_MS: AtomicU64 = AtomicU64::new(0);
static SLOW_REQUEST_MS: AtomicU64 = AtomicU64::new(0);
static QUERY_PROFILE: AtomicBool = AtomicBool::new(false);

thread_local! {
    static QUERY_COUNT: RefCell<Option<Arc<AtomicU32>>> = const { RefCell::new(None) };
}

tokio::task_local! {
    static REQUEST_QUERY_COUNT: Option<Arc<AtomicU32>>;
}

/// The limit in milliseconds for the slow query log (0 = off).
pub(crate) fn slow_query_ms() -> u64 {
    SLOW_QUERY_MS.load(Ordering::Relaxed)
}

/// The limit in milliseconds for the slow request log (0 = off).
pub(crate) fn slow_request_ms() -> u64 {
    SLOW_REQUEST_MS.load(Ordering::Relaxed)
}

/// True when the SQL statements of a request are counted.
pub(crate) fn query_profile() -> bool {
    QUERY_PROFILE.load(Ordering::Relaxed)
}

/// Takes a changed setting into the caches of the process.
pub(crate) fn apply_setting(key: &str, value: &str) {
    match key {
        SLOW_QUERY_KEY => {
            let ms = value.trim().parse::<i64>().unwrap_or(0).max(0) as u64;
            SLOW_QUERY_MS.store(ms, Ordering::Relaxed);
        }
        SLOW_REQUEST_KEY => {
            let ms = value.trim().parse::<i64>().unwrap_or(0).max(0) as u64;
            SLOW_REQUEST_MS.store(ms, Ordering::Relaxed);
        }
        QUERY_PROFILE_KEY => {
            QUERY_PROFILE.store(matches!(value, "true" | "1"), Ordering::Relaxed);
        }
        _ => {}
    }
}

/// Reads the performance settings of the office, when their areas are in the program.
pub(crate) fn refresh(r: &Reader) -> Result<()> {
    let has = |key: &str| r.registry().settings.contains_key(key);
    if has(SLOW_QUERY_KEY) {
        apply_setting(
            SLOW_QUERY_KEY,
            &r.setting::<i64>(SLOW_QUERY_KEY)?.to_string(),
        );
    }
    if has(SLOW_REQUEST_KEY) {
        apply_setting(
            SLOW_REQUEST_KEY,
            &r.setting::<i64>(SLOW_REQUEST_KEY)?.to_string(),
        );
    }
    if has(QUERY_PROFILE_KEY) {
        apply_setting(
            QUERY_PROFILE_KEY,
            &r.setting::<bool>(QUERY_PROFILE_KEY)?.to_string(),
        );
    }
    Ok(())
}

/// Registers the SQLite profile callback of one connection. It logs the SQL text of a slow
/// statement and counts statements while a request asked for it.
pub(crate) fn trace_connection(c: &Connection) {
    c.trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, Some(on_profile));
}

fn on_profile(event: TraceEvent<'_>) {
    let TraceEvent::Profile(stmt, duration) = event else {
        return;
    };
    tick_query();
    let limit = slow_query_ms();
    if limit == 0 {
        return;
    }
    let ms = duration.as_secs_f64() * 1000.0;
    if ms >= limit as f64 {
        let sql: String = stmt.sql().chars().take(2000).collect();
        tracing::warn!("slow query ({ms:.1} ms): {sql}");
    }
}

/// A request, and its query count when the profile setting is on.
pub(crate) async fn scoped<F: Future>(f: F) -> (F::Output, Option<u32>) {
    if !query_profile() {
        return (f.await, None);
    }
    let counter = Arc::new(AtomicU32::new(0));
    let out = REQUEST_QUERY_COUNT.scope(Some(counter.clone()), f).await;
    (out, Some(counter.load(Ordering::Relaxed)))
}

/// The query counter of the request in hand, for the blocking task of a database call.
pub(crate) fn current_counter() -> Option<Arc<AtomicU32>> {
    REQUEST_QUERY_COUNT.try_with(|c| c.clone()).ok().flatten()
}

fn tick_query() {
    QUERY_COUNT.with(|cell| {
        if let Some(counter) = cell.borrow().as_ref() {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });
}

/// Puts the counter of the request on this thread for one database call; restores it on drop.
pub(crate) struct CountGuard(Option<Arc<AtomicU32>>);

impl Drop for CountGuard {
    fn drop(&mut self) {
        let previous = self.0.take();
        QUERY_COUNT.with(|cell| *cell.borrow_mut() = previous);
    }
}

pub(crate) fn count_on_thread(counter: Option<Arc<AtomicU32>>) -> CountGuard {
    let previous = QUERY_COUNT.with(|cell| std::mem::replace(&mut *cell.borrow_mut(), counter));
    CountGuard(previous)
}
