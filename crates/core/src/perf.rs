//! Slow query log, slow request log and query counting per request.
//!
//! The switches are office settings: `slow_query_log_ms` (0 = off), `slow_request_log_ms`
//! (0 = off) and `perf_query_profile` (count the SQL statements of a request for the slow
//! request log). The values of bound parameters are never logged: only the SQL text.
//! Each program in the process has its own values (keyed by its shared state).

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use rusqlite::Connection;
use rusqlite::trace::{TraceEvent, TraceEventCodes};

use crate::db::Reader;
use crate::error::Result;

pub const SLOW_QUERY_KEY: &str = "slow_query_log_ms";
pub const SLOW_REQUEST_KEY: &str = "slow_request_log_ms";
pub const QUERY_PROFILE_KEY: &str = "perf_query_profile";

#[derive(Default)]
pub(crate) struct PerfCell {
    slow_query_ms: AtomicU64,
    slow_request_ms: AtomicU64,
    query_profile: AtomicBool,
}

static CELLS: LazyLock<RwLock<HashMap<usize, Arc<PerfCell>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// The settings of one program (the id comes from its shared state).
pub(crate) fn cell(instance: usize) -> Arc<PerfCell> {
    if let Some(found) = CELLS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&instance)
    {
        return found.clone();
    }
    let mut cells = CELLS.write().unwrap_or_else(|e| e.into_inner());
    cells
        .entry(instance)
        .or_insert_with(|| Arc::new(PerfCell::default()))
        .clone()
}

/// The limit in milliseconds for the slow request log (0 = off).
pub(crate) fn slow_request_ms(instance: usize) -> u64 {
    cell(instance).slow_request_ms.load(Ordering::Relaxed)
}

/// True when the SQL statements of a request are counted.
pub(crate) fn query_profile(instance: usize) -> bool {
    cell(instance).query_profile.load(Ordering::Relaxed)
}

/// Takes a changed setting into the values of one program.
pub(crate) fn apply_setting(instance: usize, key: &str, value: &str) {
    let cell = cell(instance);
    match key {
        SLOW_QUERY_KEY => {
            let ms = value.trim().parse::<i64>().unwrap_or(0).max(0) as u64;
            cell.slow_query_ms.store(ms, Ordering::Relaxed);
        }
        SLOW_REQUEST_KEY => {
            let ms = value.trim().parse::<i64>().unwrap_or(0).max(0) as u64;
            cell.slow_request_ms.store(ms, Ordering::Relaxed);
        }
        QUERY_PROFILE_KEY => {
            cell.query_profile
                .store(matches!(value, "true" | "1"), Ordering::Relaxed);
        }
        _ => {}
    }
}

/// Reads the performance settings of the office, when their areas are in the program.
pub(crate) fn refresh(instance: usize, r: &Reader) -> Result<()> {
    let has = |key: &str| r.registry().settings.contains_key(key);
    if has(SLOW_QUERY_KEY) {
        apply_setting(
            instance,
            SLOW_QUERY_KEY,
            &r.setting::<i64>(SLOW_QUERY_KEY)?.to_string(),
        );
    }
    if has(SLOW_REQUEST_KEY) {
        apply_setting(
            instance,
            SLOW_REQUEST_KEY,
            &r.setting::<i64>(SLOW_REQUEST_KEY)?.to_string(),
        );
    }
    if has(QUERY_PROFILE_KEY) {
        apply_setting(
            instance,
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

struct ThreadPerf {
    cell: Arc<PerfCell>,
    counter: Option<Arc<AtomicU32>>,
}

thread_local! {
    static THREAD_PERF: RefCell<Option<ThreadPerf>> = const { RefCell::new(None) };
}

tokio::task_local! {
    static REQUEST_QUERY_COUNT: Option<Arc<AtomicU32>>;
}

fn on_profile(event: TraceEvent<'_>) {
    let TraceEvent::Profile(stmt, duration) = event else {
        return;
    };
    let (limit, counter) = THREAD_PERF.with(|slot| match slot.borrow().as_ref() {
        Some(perf) => (
            perf.cell.slow_query_ms.load(Ordering::Relaxed),
            perf.counter.clone(),
        ),
        None => (0, None),
    });
    if let Some(counter) = counter {
        counter.fetch_add(1, Ordering::Relaxed);
    }
    if limit == 0 {
        return;
    }
    let ms = duration.as_secs_f64() * 1000.0;
    if ms >= limit as f64 {
        let sql: String = stmt.sql().chars().take(2000).collect();
        tracing::warn!("slow query ({ms:.1} ms): {sql}");
    }
}

/// A request, and its query count when asked and the profile setting is on.
pub(crate) async fn scoped<F: Future>(
    instance: usize,
    want_count: bool,
    f: F,
) -> (F::Output, Option<u32>) {
    if !want_count || !query_profile(instance) {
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

/// Puts the values of the program and the request counter on this thread for one database call;
/// restores what was there on drop.
pub(crate) struct CountGuard(Option<ThreadPerf>);

impl Drop for CountGuard {
    fn drop(&mut self) {
        let previous = self.0.take();
        THREAD_PERF.with(|slot| *slot.borrow_mut() = previous);
    }
}

pub(crate) fn count_on_thread(cell: Arc<PerfCell>, counter: Option<Arc<AtomicU32>>) -> CountGuard {
    let previous = THREAD_PERF.with(|slot| slot.borrow_mut().replace(ThreadPerf { cell, counter }));
    CountGuard(previous)
}
