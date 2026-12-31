//! The running program: database, registry, clock, files, events, mail, outside calls.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::OptionalExtension;
use tokio::sync::{Notify, broadcast, watch};

use crate::agent_access::AgentAccessStore;
use crate::auth::{RateLimit, random_token};
use crate::db::{Actor, Change, Db, Reader, Shared, Tx, open_writer};
use crate::error::{Error, Result};
use crate::events::Signal;
use crate::files::Files;
use crate::mail::Mail;
use crate::private;
use crate::registry::{Area, Registry};
use crate::seal::Sealer;
use crate::time::{Clock, Instant};

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub data_dir: PathBuf,
    /// Addresses or networks of proxies in front, besides the setting `trusted_proxies`.
    pub trusted_proxies: Vec<String>,
}

pub(crate) type Sink = Arc<Mutex<Vec<Mail>>>;

struct Inner {
    db: Db,
    shared: Arc<Shared>,
    options: Options,
    files: Files,
    dispatch: tokio::sync::Mutex<()>,
    live: broadcast::Sender<Signal>,
    /// The background tasks, so that a stop can wait for them.
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    stop: watch::Sender<bool>,
    has_user: AtomicBool,
    setup_code: String,
    limit: RateLimit,
    agent_access: AgentAccessStore,
    unknown_proxies: Mutex<BTreeSet<IpAddr>>,
    mail_sink: Mutex<Option<Sink>>,
    stand_in: Mutex<Option<String>>,
    /// Extra trusted roots for outside calls in tests only. There is no setting for this.
    #[cfg(any(test, feature = "testing"))]
    test_roots: Mutex<Vec<reqwest::Certificate>>,
    /// The hooks that still run after their reply went out.
    pending_hooks: AtomicUsize,
    hooks_done: Notify,
    stop_hook_done: AtomicBool,
}

/// Cheap to clone; all clones are the same program.
#[derive(Clone)]
pub struct App(Arc<Inner>);

/// In the data folder while the first setup is open; `twb setup-link` prints what is in it.
pub const SETUP_LINK_FILE: &str = "setup.link";
const SETUP_CODE_FILE: &str = "setup.code";

fn saved_code(dir: &std::path::Path) -> Option<String> {
    let code = std::fs::read_to_string(dir.join(SETUP_CODE_FILE)).ok()?;
    Some(code.trim().to_owned()).filter(|c| c.len() >= 20)
}

/// A file that only the user of the program can read.
fn write_private(path: &std::path::Path, text: &str) -> Result<()> {
    let mut file = private::new_file().truncate(true).open(path)?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    Ok(())
}

/// The command a person runs to print the setup link of this data folder.
pub fn setup_link_command(data_dir: &std::path::Path) -> String {
    let shown = data_dir.display().to_string();
    let arg = if shown.chars().any(char::is_whitespace) {
        format!("\"{shown}\"")
    } else {
        shown
    };
    format!("twb setup-link --data {arg}")
}

fn proxy_warning(peer: IpAddr) -> String {
    format!(
        "A proxy at {peer} sends requests, but it is not in the list of trusted proxies. All visitors \
         look like this one address, so they share one limit on wrong sign-ins. Add the address to \
         the trusted proxies."
    )
}

fn columns(c: &rusqlite::Connection, table: &str) -> Result<std::collections::HashSet<String>> {
    let mut q = c.prepare("SELECT name FROM pragma_table_info(?1)")?;
    Ok(q.query_map([table], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

impl App {
    /// Opens the data folder (makes it when new), upgrades the database, puts permissions in place.
    pub async fn open(options: Options, areas: Vec<Area>) -> Result<App> {
        let clock = Clock::default();
        if let Some(at) = crate::time::test_now_from_env() {
            clock.set(at);
        }
        App::open_with_clock(options, areas, clock).await
    }

    pub(crate) async fn open_with_clock(
        options: Options,
        areas: Vec<Area>,
        clock: Clock,
    ) -> Result<App> {
        let dir = options.data_dir.clone();
        private::folder(&dir)?;
        private::tighten(&dir);
        let mut all = vec![crate::doors::core_area()];
        all.extend(areas);
        let mut registry = Registry::build(all).map_err(Error::internal)?;
        let path = dir.join("twb.db");
        // Made here, so that SQLite gives its other files the same rights.
        private::new_file().truncate(false).open(&path)?;
        let mut writer = open_writer(&path)?;
        let report = twb_schema::migrate(&mut writer, Some(&path)).map_err(|e| {
            let mut error = Error::internal(&e);
            error.message = e.to_string();
            error
        })?;
        if let Some(copy) = report.safety_copy {
            tracing::info!(
                "database upgraded; the copy from before is {}",
                copy.display()
            );
        }
        registry.settings_columns = columns(&writer, "settings")?;
        registry.user_columns = columns(&writer, "users")?;
        let app_base_url: String = if registry.settings_columns.contains("app_base_url") {
            writer
                .query_row(
                    "SELECT coalesce(app_base_url, '') FROM settings ORDER BY id LIMIT 1",
                    [],
                    |x| x.get(0),
                )
                .optional()?
                .unwrap_or_default()
        } else {
            String::new()
        };
        let shared = Arc::new(Shared {
            registry: Arc::new(registry),
            clock,
            sealer: std::sync::RwLock::new(Sealer::load_or_create(&dir)?),
            app_base_url: Mutex::new(app_base_url),
        });
        let app = App(Arc::new(Inner {
            db: Db::new(path, writer, shared.clone())?,
            shared,
            files: Files::new(dir.join("files")),
            options,
            dispatch: tokio::sync::Mutex::new(()),
            live: broadcast::Sender::new(256),
            stop: watch::Sender::new(false),
            has_user: AtomicBool::new(false),
            setup_code: saved_code(&dir).unwrap_or_else(|| random_token()[..20].to_owned()),
            tasks: Mutex::default(),
            limit: RateLimit::default(),
            agent_access: AgentAccessStore::load(&dir),
            unknown_proxies: Mutex::default(),
            mail_sink: Mutex::new(None),
            stand_in: Mutex::new(None),
            #[cfg(any(test, feature = "testing"))]
            test_roots: Mutex::new(Vec::new()),
            pending_hooks: AtomicUsize::new(0),
            hooks_done: Notify::new(),
            stop_hook_done: AtomicBool::new(false),
        }));
        app.write(crate::seed::seed).await?;
        let instance = app.instance_id();
        app.read(move |r| crate::perf::refresh(instance, r)).await?;
        if app.has_user().await? {
            app.end_setup();
        } else {
            write_private(&dir.join(SETUP_CODE_FILE), &app.0.setup_code)?;
            tracing::info!(
                "first start: `{}` prints the link for the setup",
                setup_link_command(&dir)
            );
        }
        Ok(app)
    }

    pub async fn read<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Reader) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let cell = crate::perf::cell(self.instance_id());
        let counter = crate::perf::current_counter();
        self.0
            .db
            .read(move |r| {
                let _count = crate::perf::count_on_thread(cell, counter);
                f(r)
            })
            .await
    }

    /// A change by the program itself (jobs, listeners). Routes use `Ctx::write`, which records the person.
    pub async fn write<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Tx) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        self.write_as(Actor::system(), f).await
    }

    pub async fn write_as<T, F>(&self, actor: Actor, f: F) -> Result<T>
    where
        F: FnOnce(&Tx) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let cell = crate::perf::cell(self.instance_id());
        let counter = crate::perf::current_counter();
        self.0
            .db
            .write(actor, move |tx| {
                let _count = crate::perf::count_on_thread(cell, counter);
                f(tx)
            })
            .await
    }

    pub fn registry(&self) -> &Registry {
        &self.0.shared.registry
    }

    /// The identity of this program in the process (its shared state).
    pub fn instance_id(&self) -> usize {
        Arc::as_ptr(&self.0.shared) as usize
    }

    pub fn clock(&self) -> &Clock {
        &self.0.shared.clock
    }

    pub fn now(&self) -> Instant {
        self.clock().now()
    }

    pub fn files(&self) -> &Files {
        &self.0.files
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.0.options.data_dir
    }

    pub fn agent_access(&self) -> &AgentAccessStore {
        &self.0.agent_access
    }

    /// The office web address (`app_base_url`), kept where CORS can read it without a query.
    pub(crate) fn base_url(&self) -> String {
        self.0
            .shared
            .app_base_url
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn database_path(&self) -> &std::path::Path {
        self.0.db.path()
    }

    /// A hash of `secret.key`, not the key.
    pub fn secret_key_fingerprint(&self) -> String {
        self.0
            .shared
            .sealer
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .fingerprint()
    }

    /// Swaps the database file with a checked SQLite file; a failure keeps the old database.
    pub async fn replace_database(&self, staged: &std::path::Path) -> Result<()> {
        self.0.db.replace_file(staged).await
    }

    /// Puts a `secret.key` file into the data folder and uses its key at once.
    pub fn replace_secret_key(&self, bytes: &[u8]) -> Result<()> {
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| Error::invalid("The secret key file must have 32 bytes."))?;
        let path = self.data_dir().join("secret.key");
        let mut file = private::new_file().truncate(true).open(&path)?;
        std::io::Write::write_all(&mut file, &key)?;
        file.sync_all()?;
        *self
            .0
            .shared
            .sealer
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Sealer::from_bytes(key);
        Ok(())
    }

    /// A call to another program, with the address guard.
    pub async fn send(&self, request: crate::http::Request) -> Result<crate::http::Reply> {
        crate::http::send(self, request).await
    }

    /// Every route. The server adds the screens and the security headers around it.
    pub fn router(&self) -> axum::Router {
        crate::web::router(self)
    }

    /// Starts the clock jobs and the delivery of events.
    pub fn start(&self) {
        let jobs = tokio::spawn(crate::jobs::runner(self.clone()));
        let app = self.clone();
        let wake = app.0.db.wake();
        let events = tokio::spawn(async move {
            let mut stop = app.stopped();
            loop {
                if let Err(e) = crate::events::dispatch(&app).await {
                    tracing::warn!("events: {e}");
                }
                // Sooner when a listener is to be tried again.
                let mut pause = 30;
                if let Ok(Some(at)) = crate::events::next_try(&app).await {
                    pause = at.seconds_since(app.now()).clamp(1, pause);
                }
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(std::time::Duration::from_secs(pause as u64)) => {}
                    _ = stop.wait_for(|s| *s) => return,
                }
            }
        });
        let mut tasks = self.0.tasks.lock().unwrap_or_else(|e| e.into_inner());
        tasks.extend([jobs, events]);
    }

    /// Ends jobs and open live connections.
    pub fn stop(&self) {
        self.0.stop.send_replace(true);
    }

    /// [`App::stop`], and then waits until the work in hand is done: the running jobs, the event
    /// and the mail that are being handed on. At most 10 seconds. Then runs the hook for a clean
    /// stop, when an area registered one.
    pub async fn shutdown(&self) {
        self.stop();
        let tasks = std::mem::take(&mut *self.0.tasks.lock().unwrap_or_else(|e| e.into_inner()));
        let all = async {
            for task in tasks {
                let _ = task.await;
            }
        };
        if tokio::time::timeout(Duration::from_secs(10), all)
            .await
            .is_err()
        {
            tracing::warn!("stopped with work still running; it is done again at the next start");
        }
        if let Some(hook) = self.registry().hooks.as_ref().and_then(|h| h.stop)
            && !self.0.stop_hook_done.swap(true, Ordering::SeqCst)
        {
            let call = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (hook)(self)));
            match call {
                Ok(fut) => {
                    if tokio::time::timeout(Duration::from_secs(10), fut)
                        .await
                        .is_err()
                    {
                        tracing::warn!("the clean stop hook did not finish in 10 seconds");
                    }
                }
                Err(_) => tracing::warn!("the clean stop hook failed"),
            }
        }
    }

    /// Runs a hook after its reply went out. A hook that fails or panics is logged and changes
    /// nothing; the reply is not held up.
    pub(crate) fn spawn_hook(&self, label: &'static str, fut: crate::hooks::HookFuture) {
        self.0.pending_hooks.fetch_add(1, Ordering::SeqCst);
        let app = self.clone();
        tokio::spawn(async move {
            struct Done(App);
            impl Drop for Done {
                fn drop(&mut self) {
                    if self.0.0.pending_hooks.fetch_sub(1, Ordering::SeqCst) == 1 {
                        self.0.0.hooks_done.notify_waiters();
                    }
                }
            }
            let done = Done(app);
            if let Err(e) = fut.await {
                tracing::warn!("{label} hook failed: {}", e.message);
            }
            drop(done);
        });
    }

    /// Returns when no hook that runs after a reply is still running (tests).
    pub async fn wait_for_hooks(&self) {
        loop {
            let notified = self.0.hooks_done.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.0.pending_hooks.load(Ordering::SeqCst) == 0 {
                return;
            }
            notified.await;
        }
    }

    /// Returns when `stop` was called.
    pub async fn stop_requested(&self) {
        let _ = self.stopped().wait_for(|s| *s).await;
    }

    /// True after [`App::stop`]: a job with many items stops between two of them.
    pub fn stopping(&self) -> bool {
        *self.0.stop.borrow()
    }

    /// Wakes the delivery of events.
    pub(crate) fn wake(&self) {
        self.0.db.wake().notify_one();
    }

    pub(crate) fn stopped(&self) -> watch::Receiver<bool> {
        self.0.stop.subscribe()
    }

    /// Call after a person was archived, signed out or lost rights: open live streams look again at
    /// once (they also do so by themselves every few seconds).
    pub fn recheck_live(&self) {
        self.send_live(Signal::Check);
    }

    pub(crate) fn dispatch_lock(&self) -> &tokio::sync::Mutex<()> {
        &self.0.dispatch
    }

    pub(crate) fn send_live(&self, signal: Signal) {
        // Nobody listening is not an error.
        let _ = self.0.live.send(signal);
    }

    pub(crate) fn live(&self) -> broadcast::Receiver<Signal> {
        self.0.live.subscribe()
    }

    pub(crate) async fn has_user(&self) -> Result<bool> {
        if self.0.has_user.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let found = self
            .read(|r| Ok(r.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |x| x.get(0))?))
            .await?;
        self.0.has_user.store(found, Ordering::Relaxed);
        Ok(found)
    }

    /// The one-time code that the first setup needs.
    pub(crate) fn setup_code(&self) -> &str {
        &self.0.setup_code
    }

    /// The link for the first setup of the program at `base` (`http://host:port`), also written to
    /// [`SETUP_LINK_FILE`] in the data folder. `None` when the first admin exists. The code is behind
    /// the `#`: a browser does not send that part to any server.
    pub fn setup_link(&self, base: &str) -> Result<Option<String>> {
        if self.0.has_user.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let configured = self
            .0
            .shared
            .app_base_url
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let base = if configured.trim().is_empty() {
            base
        } else {
            configured.trim()
        };
        let link = format!(
            "{}/setup#code={}",
            base.trim_end_matches('/'),
            self.0.setup_code
        );
        write_private(&self.data_dir().join(SETUP_LINK_FILE), &link)?;
        Ok(Some(link))
    }

    /// A one-time sign-in link for an active administrator, made on the server computer
    /// (`twb setup-link`) when the company sign-in service cannot be reached. The link works once
    /// and for 15 minutes. Without `username` the first active administrator is chosen.
    pub async fn recovery_link(&self, base: &str, username: Option<&str>) -> Result<String> {
        let configured: String = if self.0.shared.registry.settings.contains_key("app_base_url") {
            self.read(|r| r.setting::<String>("app_base_url")).await?
        } else {
            String::new()
        };
        let base = if configured.trim().is_empty() {
            base.to_owned()
        } else {
            configured.trim().to_owned()
        };
        let code = crate::auth::random_token();
        let until = self
            .now()
            .add_seconds(crate::doors::RECOVERY_SECONDS)
            .unix();
        let code_for_write = code.clone();
        let wanted = username
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(str::to_owned);
        self.write(move |tx| {
            let admin: Option<(i64, String)> = match &wanted {
                Some(name) => tx
                    .query_row(
                        "SELECT id, username FROM users WHERE lower(username) = lower(?1) AND is_active = 1
                         AND (role = 'admin' OR EXISTS (SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                              WHERE ur.user_id = users.id AND r.name IN ('admin', 'super_admin')))",
                        [name],
                        |x| Ok((x.get(0)?, x.get(1)?)),
                    )
                    .optional()?,
                None => tx
                    .query_row(
                        "SELECT id, username FROM users WHERE is_active = 1
                         AND (role = 'admin' OR EXISTS (SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                              WHERE ur.user_id = users.id AND r.name IN ('admin', 'super_admin')))
                         ORDER BY id ASC LIMIT 1",
                        [],
                        |x| Ok((x.get(0)?, x.get(1)?)),
                    )
                    .optional()?,
            };
            let Some((id, name)) = admin else {
                return Err(Error::conflict(
                    "There is no active administrator for a one-time sign-in link.",
                ));
            };
            let payload = format!("recovery:{id}:{until}:{code_for_write}");
            let sealed = tx.seal(&payload)?;
            tx.execute(
                "INSERT INTO core_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                (crate::doors::RECOVERY_KEY, sealed),
            )?;
            tx.log(
                Change::new("recovery_link", "user", id, &name)
                    .describe("One-time sign-in link made on the server computer"),
            )?;
            Ok(())
        })
        .await?;
        Ok(format!(
            "{}/sign-in#recovery={code}",
            base.trim_end_matches('/')
        ))
    }

    /// Closes the database connections now (tests remove their folder after this).
    #[cfg(feature = "testing")]
    pub(crate) fn close_database(&self) {
        self.0.db.close();
    }

    /// The code and the link end when the first admin exists.
    pub(crate) fn end_setup(&self) {
        self.0.has_user.store(true, Ordering::Relaxed);
        for name in [SETUP_CODE_FILE, SETUP_LINK_FILE] {
            let _ = std::fs::remove_file(self.data_dir().join(name));
        }
    }

    pub(crate) fn limit(&self) -> &RateLimit {
        &self.0.limit
    }

    pub(crate) fn extra_proxies(&self) -> &[String] {
        &self.0.options.trusted_proxies
    }

    pub(crate) fn mail_sink(&self) -> Option<Sink> {
        self.0
            .mail_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn set_mail_sink(&self, sink: Sink) {
        *self.0.mail_sink.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink);
    }

    pub(crate) fn stand_in_url(&self) -> Option<String> {
        self.0
            .stand_in
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Trusts one more CA certificate (PEM) for outside calls in this test program only. There is
    /// no office setting that does this.
    #[cfg(any(test, feature = "testing"))]
    pub fn trust_test_ca(&self, pem: &[u8]) -> Result<()> {
        let certificate = reqwest::Certificate::from_pem(pem)
            .map_err(|_| Error::invalid("The test CA is not a PEM certificate."))?;
        self.0
            .test_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(certificate);
        Ok(())
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn test_roots(&self) -> Vec<reqwest::Certificate> {
        self.0
            .test_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    #[cfg(not(any(test, feature = "testing")))]
    pub(crate) fn test_roots(&self) -> Vec<reqwest::Certificate> {
        Vec::new()
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn set_stand_in(&self, url: String) {
        *self.0.stand_in.lock().unwrap_or_else(|e| e.into_inner()) = Some(url);
    }

    /// A peer that is not a trusted proxy sent forwarded headers. Said once for each address.
    pub(crate) fn note_unknown_proxy(&self, peer: IpAddr) {
        let mut seen = self
            .0
            .unknown_proxies
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if seen.len() < 20 && seen.insert(peer) {
            tracing::warn!("{}", proxy_warning(peer));
        }
    }

    /// What is wrong with how the program is set up, in words for the system page.
    pub fn warnings(&self) -> Vec<String> {
        let seen = self
            .0
            .unknown_proxies
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        seen.iter().map(|ip| proxy_warning(*ip)).collect()
    }

    /// True when the peer is one of the proxies.
    pub(crate) fn is_proxy(peer: IpAddr, list: &[&str]) -> bool {
        list.iter().any(|e| {
            e.parse::<IpAddr>().is_ok_and(|a| a == peer)
                || e.parse::<ipnet::IpNet>().is_ok_and(|n| n.contains(&peer))
        })
    }
}
