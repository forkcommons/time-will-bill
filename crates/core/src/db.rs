//! The one SQLite file: one writer, several readers, everything on the blocking pool.
//!
//! `db.read(|r| ...)` gets a [`Reader`] (read only, one snapshot). `db.write(|tx| ...)` gets a [`Tx`]:
//! one transaction for the whole action, committed when the closure returns `Ok`. A `&Tx` is also a
//! `&Reader`, and a `&Reader` is also a `&rusqlite::Connection`.

use std::cell::Cell;
use std::net::IpAddr;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::functions::FunctionFlags;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Notify, Semaphore};

use crate::error::{Error, Result};
use crate::events::Audience;
use crate::mail::Mail;
use crate::registry::Registry;
use crate::seal::Sealer;
use crate::time::{Clock, Date, Instant, Tz, zone};
use crate::user::User;

const READERS: usize = 4;

/// What every reader and transaction can reach beside the database.
pub struct Shared {
    pub registry: Arc<Registry>,
    pub clock: Clock,
    pub sealer: std::sync::RwLock<Sealer>,
    /// `app_base_url`, kept here so that `App::setup_link` can use it without a query.
    pub(crate) app_base_url: Mutex<String>,
}

/// Who writes, for the activity log.
#[derive(Debug, Clone, Default)]
pub struct Actor {
    pub user_id: Option<i64>,
    pub ip: Option<IpAddr>,
    pub user_agent: Option<String>,
    pub path: Option<String>,
}

impl Actor {
    /// The program itself: jobs, listeners, command line.
    pub fn system() -> Self {
        Self::default()
    }

    pub fn user(id: i64) -> Self {
        Self {
            user_id: Some(id),
            ..Self::default()
        }
    }
}

struct Inner {
    path: PathBuf,
    writer: Mutex<Option<Connection>>,
    readers: Mutex<Vec<Connection>>,
    permits: Arc<Semaphore>,
    /// Told when a change wrote events.
    wake: Arc<Notify>,
    shared: Arc<Shared>,
}

#[derive(Clone)]
pub struct Db(Arc<Inner>);

fn configure(c: &Connection) -> rusqlite::Result<()> {
    c.busy_timeout(Duration::from_secs(10))?;
    c.pragma_update(None, "foreign_keys", true)?;
    add_functions(c)?;
    crate::perf::trace_connection(c);
    Ok(())
}

/// `twb_lower(text)`: small letters in every language. SQLite's own `lower` and `LIKE` know only a to z.
fn add_functions(c: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    c.create_scalar_function("twb_lower", 1, flags, |x| {
        Ok(match x.get_raw(0) {
            ValueRef::Null => None,
            ValueRef::Text(t) => Some(String::from_utf8_lossy(t).to_lowercase()),
            ValueRef::Integer(i) => Some(i.to_string()),
            ValueRef::Real(f) => Some(f.to_string()),
            ValueRef::Blob(_) => None,
        })
    })
}

pub(crate) fn open_writer(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    configure(&c)?;
    c.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    c.pragma_update(None, "synchronous", "FULL")?;
    Ok(c)
}

fn open_reader(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure(&c)?;
    c.pragma_update(None, "query_only", true)?;
    Ok(c)
}

fn open_pool(path: &Path) -> Result<(Connection, Vec<Connection>)> {
    let writer = open_writer(path)?;
    let mut readers = Vec::with_capacity(READERS);
    for _ in 0..READERS {
        readers.push(open_reader(path)?);
    }
    Ok((writer, readers))
}

fn remove_side_files(path: &Path) {
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", path.display()));
        let _ = std::fs::remove_file(side);
    }
}

fn replace_file_blocking(inner: &Inner, staged: &Path) -> Result<()> {
    let mut writer_guard = inner.writer.lock().unwrap_or_else(|e| e.into_inner());
    let mut readers_guard = inner.readers.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(conn) = writer_guard.as_ref() {
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }
    drop(writer_guard.take());
    readers_guard.clear();
    let live = inner.path.clone();
    let hold = live.with_file_name(format!(
        ".twb-old-{}.db",
        crate::auth::random_token()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(12)
            .collect::<String>()
    ));
    remove_side_files(&live);
    if live.is_file() && std::fs::rename(&live, &hold).is_err() {
        // Nothing changed: open the old database again.
        let (writer, readers) = open_pool(&live)?;
        *writer_guard = Some(writer);
        *readers_guard = readers;
        return Err(Error::internal("the database file could not be moved"));
    }
    if std::fs::rename(staged, &live).is_err() {
        let _ = std::fs::rename(&hold, &live);
        let (writer, readers) = open_pool(&live)?;
        *writer_guard = Some(writer);
        *readers_guard = readers;
        return Err(Error::internal(
            "the restored database file could not be put in place",
        ));
    }
    remove_side_files(&live);
    match open_pool(&live) {
        Ok((writer, readers)) => {
            *writer_guard = Some(writer);
            *readers_guard = readers;
            let _ = std::fs::remove_file(&hold);
            Ok(())
        }
        Err(e) => {
            // Put the old database back.
            let _ = std::fs::rename(&live, staged);
            let _ = std::fs::rename(&hold, &live);
            if let Ok((writer, readers)) = open_pool(&live) {
                *writer_guard = Some(writer);
                *readers_guard = readers;
            }
            Err(Error::internal(e))
        }
    }
}

struct Pooled<'a> {
    inner: &'a Inner,
    conn: Option<Connection>,
}

impl Drop for Pooled<'_> {
    fn drop(&mut self) {
        if let Some(c) = self.conn.take() {
            self.inner
                .readers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(c);
        }
    }
}

impl Db {
    /// `writer` must be migrated already.
    pub(crate) fn new(path: PathBuf, writer: Connection, shared: Arc<Shared>) -> Result<Db> {
        let mut readers = Vec::with_capacity(READERS);
        for _ in 0..READERS {
            let c = Connection::open_with_flags(
                &path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            configure(&c)?;
            c.pragma_update(None, "query_only", true)?;
            readers.push(c);
        }
        Ok(Db(Arc::new(Inner {
            path,
            writer: Mutex::new(Some(writer)),
            readers: Mutex::new(readers),
            permits: Arc::new(Semaphore::new(READERS)),
            wake: Arc::default(),
            shared,
        })))
    }

    pub fn path(&self) -> &Path {
        &self.0.path
    }

    /// Swaps the database file with a ready SQLite file. No read or write is in hand while the
    /// files change. A failure puts the old file and its connections back.
    pub async fn replace_file(&self, staged: &Path) -> Result<()> {
        let permits = self
            .0
            .permits
            .clone()
            .acquire_many_owned(READERS as u32)
            .await
            .map_err(Error::internal)?;
        let inner = self.0.clone();
        let staged = staged.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let _permits = permits;
            replace_file_blocking(&inner, &staged)
        })
        .await
        .map_err(Error::internal)?
    }

    /// Closes every connection now, so that Windows lets go of the database file.
    #[cfg(feature = "testing")]
    pub(crate) fn close(&self) {
        if let Ok(mut writer) = self.0.writer.lock() {
            *writer = None;
        }
        if let Ok(mut readers) = self.0.readers.lock() {
            readers.clear();
        }
    }

    pub async fn read<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Reader) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        // The permit goes into the task: a request that is dropped does not free the connection that the
        // task still holds.
        let permit = self
            .0
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(Error::internal)?;
        let inner = self.0.clone();
        tokio::task::spawn_blocking(move || {
            // Dropped last, after the connection is back.
            let _permit = permit;
            let conn = inner
                .readers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pop();
            let pooled = Pooled {
                inner: &inner,
                conn,
            };
            let conn = pooled
                .conn
                .as_ref()
                .ok_or_else(|| Error::internal("no reader left"))?;
            let snapshot = conn.unchecked_transaction()?;
            f(&Reader {
                conn: &snapshot,
                shared: &inner.shared,
            })
        })
        .await
        .map_err(Error::internal)?
    }

    /// Told after each commit that wrote events.
    pub(crate) fn wake(&self) -> Arc<Notify> {
        self.0.wake.clone()
    }

    pub(crate) async fn write<T, F>(&self, actor: Actor, f: F) -> Result<T>
    where
        F: FnOnce(&Tx) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let inner = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = inner.writer.lock().unwrap_or_else(|e| e.into_inner());
            let conn = guard
                .as_mut()
                .ok_or_else(|| Error::internal("the database is closed"))?;
            let transaction = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (value, events) = {
                let tx = Tx {
                    reader: Reader {
                        conn: &transaction,
                        shared: &inner.shared,
                    },
                    actor,
                    events: Cell::new(0),
                };
                (f(&tx)?, tx.events.get())
            };
            transaction.commit()?;
            // From inside the task: also when nobody waits for the result any more.
            if events > 0 {
                inner.wake.notify_one();
            }
            Ok(value)
        })
        .await
        .map_err(Error::internal)?
    }
}

/// Read access inside one snapshot.
pub struct Reader<'a> {
    conn: &'a Connection,
    pub(crate) shared: &'a Arc<Shared>,
}

impl Deref for Reader<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Reader<'_> {
    pub fn now(&self) -> Instant {
        self.shared.clock.now()
    }

    pub fn registry(&self) -> &Registry {
        &self.shared.registry
    }

    /// The identity of this program in the process (its shared state).
    pub fn instance_id(&self) -> usize {
        Arc::as_ptr(self.shared) as usize
    }

    /// The time zone of the office.
    pub fn office_zone(&self) -> Result<Tz> {
        let name: String = self.setting("timezone")?;
        Ok(zone(&name).unwrap_or(chrono_tz::UTC))
    }

    /// The time zone of the person, else of the office.
    pub fn zone_of(&self, user: &User) -> Result<Tz> {
        match user.timezone.as_deref().map(zone) {
            Some(Ok(tz)) => Ok(tz),
            _ => self.office_zone(),
        }
    }

    /// Today in the office.
    pub fn today(&self) -> Result<Date> {
        Ok(self.now().date_in(self.office_zone()?))
    }

    /// Today where this person is.
    pub fn today_for(&self, user: &User) -> Result<Date> {
        Ok(self.now().date_in(self.zone_of(user)?))
    }

    /// Opens a value that was stored with `seal`.
    pub fn unseal(&self, stored: &str) -> Result<String> {
        self.shared
            .sealer
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .open(stored)
    }

    pub fn seal(&self, text: &str) -> Result<String> {
        self.shared
            .sealer
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .seal(text)
    }

    /// A hash of `secret.key`, not the key. A backup keeps it to compare at restore.
    pub fn secret_key_fingerprint(&self) -> String {
        self.shared
            .sealer
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .fingerprint()
    }

    /// True when this key is a price or a cost that the person may not see.
    pub(crate) fn hidden_from(&self, key: &str, user: &User) -> bool {
        let r = &self.shared.registry;
        (!user.see_prices() && r.all_price_keys.contains(key))
            || (!user.see_costs() && r.all_cost_keys.contains(key))
    }

    /// Sets hidden prices and costs to `null` in a value that did not come straight from a route of the
    /// area that owns them, such as old states in the activity log. Uses the keys of all areas.
    pub fn hide_money(&self, value: &mut Value, user: &User) {
        let r = &self.shared.registry;
        crate::web::hide_keys(
            value,
            &r.all_price_keys,
            user.see_prices(),
            &[],
            &r.all_cost_keys,
            user.see_costs(),
        );
    }
}

/// The transaction of one action.
pub struct Tx<'a> {
    reader: Reader<'a>,
    actor: Actor,
    events: Cell<u32>,
}

impl<'a> Deref for Tx<'a> {
    type Target = Reader<'a>;
    fn deref(&self) -> &Reader<'a> {
        &self.reader
    }
}

/// One entry of the activity log. Build with [`Change::created`], [`Change::updated`] or
/// [`Change::deleted`], add `before` and `after`, then `tx.log(change)`.
#[derive(Debug, Clone)]
pub struct Change {
    action: &'static str,
    entity_type: &'static str,
    entity_id: i64,
    name: String,
    description: Option<String>,
    before: Option<Value>,
    after: Option<Value>,
}

impl Change {
    pub fn new(
        action: &'static str,
        entity_type: &'static str,
        entity_id: i64,
        name: impl Into<String>,
    ) -> Self {
        Self {
            action,
            entity_type,
            entity_id,
            name: name.into(),
            description: None,
            before: None,
            after: None,
        }
    }

    pub fn created(entity_type: &'static str, entity_id: i64, name: impl Into<String>) -> Self {
        Self::new("created", entity_type, entity_id, name)
    }

    pub fn updated(entity_type: &'static str, entity_id: i64, name: impl Into<String>) -> Self {
        Self::new("updated", entity_type, entity_id, name)
    }

    pub fn deleted(entity_type: &'static str, entity_id: i64, name: impl Into<String>) -> Self {
        Self::new("deleted", entity_type, entity_id, name)
    }

    /// A sentence for the activity feed. Do not put prices in it: it is not filtered.
    pub fn describe(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub fn before(mut self, value: &impl Serialize) -> Self {
        self.before = serde_json::to_value(value).ok();
        self
    }

    pub fn after(mut self, value: &impl Serialize) -> Self {
        self.after = serde_json::to_value(value).ok();
        self
    }
}

const SECRET_WORDS: [&str; 5] = ["password", "secret", "token", "api_key", "hash"];

fn strip_secrets(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                let key = key.to_ascii_lowercase();
                if SECRET_WORDS.iter().any(|w| key.contains(w)) {
                    *value = Value::String("[hidden]".into());
                } else {
                    strip_secrets(value);
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(strip_secrets),
        _ => {}
    }
}

impl Tx<'_> {
    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// Writes the change to the audit log and, when a person did it, to the activity feed.
    pub fn log(&self, mut change: Change) -> Result<()> {
        let now = self.now();
        for v in [&mut change.before, &mut change.after]
            .into_iter()
            .flatten()
        {
            strip_secrets(v);
        }
        let text = |v: &Option<Value>| v.as_ref().map(Value::to_string);
        let ip = self.actor.ip.map(|ip| ip.to_string());
        self.execute(
            "INSERT INTO audit_logs (user_id, entity_type, entity_id, entity_name, action, change_description,
                 full_old_state, full_new_state, ip_address, user_agent, request_path, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            rusqlite::params![
                self.actor.user_id,
                change.entity_type,
                change.entity_id,
                change.name,
                change.action,
                change.description,
                text(&change.before),
                text(&change.after),
                ip,
                self.actor.user_agent,
                self.actor.path,
                now
            ],
        )?;
        if let Some(user_id) = self.actor.user_id {
            self.execute(
                "INSERT INTO activities (user_id, action, entity_type, entity_id, entity_name, description,
                     ip_address, user_agent, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    user_id,
                    change.action,
                    change.entity_type,
                    change.entity_id,
                    change.name,
                    change.description,
                    ip,
                    self.actor.user_agent,
                    now
                ],
            )?;
        }
        Ok(())
    }

    /// Something that others react to. Listeners and the live screens get it after the commit, at least
    /// once. Put an `id` in the payload; never a secret.
    pub fn event(&self, name: &str, payload: Value) -> Result<()> {
        self.event_for(name, payload, &Audience::default())
    }

    /// Runs the listeners that upper areas added with `Area::on_in_tx` for this name, inside this
    /// transaction. A listener that fails fails the whole write, so a change is never half done.
    /// The listener runs once per call and is not retried. The last value that is not null is
    /// returned. A call with no listener is an error, so a delegated write is never lost in silence.
    pub fn in_tx(&self, name: &str, payload: Value) -> Result<Value> {
        let mut answer = Value::Null;
        let mut matched = 0;
        for listener in self.registry().in_tx_listeners() {
            if listener.matches(name) {
                matched += 1;
                let value = (listener.run)(self, &payload)?;
                if !value.is_null() {
                    answer = value;
                }
            }
        }
        if matched == 0 {
            return Err(Error::internal(format!("no listener for {name}")));
        }
        Ok(answer)
    }

    /// Runs the steps that other areas added with `Area::project_delete` for this name, inside the
    /// transaction of a project delete. A step that fails fails the whole delete. A call with no
    /// step is an error, so rows of another area are never left behind to break the delete.
    pub fn project_delete(&self, name: &str, id: i64) -> Result<()> {
        let mut matched = 0;
        for hook in self.registry().project_delete_hooks() {
            if hook.matches(name) {
                matched += 1;
                (hook.run)(self, id)?;
            }
        }
        if matched == 0 {
            return Err(Error::internal(format!(
                "no project delete listener for {name}"
            )));
        }
        Ok(())
    }

    /// [`Tx::event`] that the live screens tell only to some people, such as the owner of a row.
    pub fn event_for(&self, name: &str, payload: Value, audience: &Audience) -> Result<()> {
        if !self.shared.registry.events.contains(name) {
            return Err(Error::internal(format!(
                "event {name} is not declared in an area"
            )));
        }
        self.execute(
            "INSERT INTO core_events (name, payload, actor_id, created_at, audience) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                name,
                payload.to_string(),
                self.actor.user_id,
                self.now(),
                (*audience != Audience::default())
                    .then(|| serde_json::to_string(audience))
                    .transpose()?
            ],
        )?;
        self.events.set(self.events.get() + 1);
        Ok(())
    }

    /// Puts a mail in the queue. It goes out after the commit.
    pub fn mail(&self, mail: &Mail) -> Result<i64> {
        mail.check()?;
        let now = self.now();
        self.execute(
            "INSERT INTO core_mail_queue (message, next_try_at, created_at) VALUES (?1, ?2, ?2)",
            rusqlite::params![serde_json::to_string(mail)?, now],
        )?;
        Ok(self.last_insert_rowid())
    }
}
