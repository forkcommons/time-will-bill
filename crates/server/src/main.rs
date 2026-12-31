//! `twb`: starts Time Will Bill on this computer and opens the browser.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use twb_core::{App, Options, serde_json};

const HELP: &str = "Time Will Bill

  twb [options]
  twb setup-link [--data <folder>] [--user <name>] [--base <url>]
      print the link for the first setup; after setup, a one-time sign-in link for an administrator
  twb backup [--data <folder>] [--to <file>]   make a full backup archive now
  twb restore [--data <folder>] <backup.zip>  restore a backup archive
      [--secret-key <file>] [--without-key]   when the backup was made with another secret key
  twb mcp [--data <folder>] [--api-key <key>]   AI helper tools (MCP) over stdin and stdout
  twb doctor [--data <folder>] [--listen <address>] [--port <number>] [--json]
      check data folder, database, agent-access policy, and listen address without changing files

  --data <folder>        where the database, files and logs are (or TWB_DATA)
  --listen <address>     default 127.0.0.1, only this computer (or TWB_LISTEN); 0.0.0.0 for the network
  --port <number>        default 8088 (or TWB_PORT)
  --trusted-proxy <a>    address or network of a proxy in front; may be given more than once
  --no-browser           do not open the browser
  --describe             print routes, settings, jobs, events, permissions and tables as JSON
  --to <file>            for backup: also write the archive to this file
  --secret-key <file>    for restore: the old secret.key that goes with the backup
  --without-key          for restore: go on without the old secret.key
  --api-key <key>        for mcp: the API key of the person the tools act as (or TWB_API_TOKEN)
  --version
  --help";

#[derive(Debug, PartialEq)]
struct Args {
    data: Option<PathBuf>,
    listen: SocketAddr,
    proxies: Vec<String>,
    browser: bool,
    describe: bool,
    setup_link: bool,
    backup: bool,
    restore: bool,
    to: Option<PathBuf>,
    archive: Option<PathBuf>,
    secret_key: Option<PathBuf>,
    without_key: bool,
    user: Option<String>,
    base: Option<String>,
    mcp: bool,
    doctor: bool,
    json: bool,
    api_key: Option<String>,
    print: Option<&'static str>,
}

fn parse(
    mut args: impl Iterator<Item = String>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Args, String> {
    let mut data = env("TWB_DATA").map(PathBuf::from);
    let mut address = env("TWB_LISTEN");
    let mut port = env("TWB_PORT");
    let (mut proxies, mut browser, mut describe, mut print) = (Vec::new(), true, false, None);
    let mut setup_link = false;
    let (mut backup, mut restore, mut to, mut archive) = (false, false, None, None);
    let mut secret_key = None;
    let mut without_key = false;
    let mut user = None;
    let mut base = None;
    let (mut mcp, mut doctor, mut json, mut api_key) = (false, false, false, None);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--data" => data = Some(PathBuf::from(value()?)),
            "--listen" => address = Some(value()?),
            "--port" => port = Some(value()?),
            "--trusted-proxy" => proxies.push(value()?),
            "--to" | "-o" => to = Some(PathBuf::from(value()?)),
            "--user" => user = Some(value()?),
            "--base" => base = Some(value()?),
            "--secret-key" => secret_key = Some(PathBuf::from(value()?)),
            "--without-key" => without_key = true,
            "--api-key" => api_key = Some(value()?),
            "--no-browser" => browser = false,
            "--describe" => describe = true,
            "--json" => json = true,
            "setup-link" => setup_link = true,
            "backup" => backup = true,
            "restore" => restore = true,
            "mcp" => mcp = true,
            "doctor" => doctor = true,
            "--help" | "-h" => print = Some(HELP),
            "--version" | "-V" => print = Some(concat!("twb ", env!("TWB_BUILD_VERSION"))),
            other if !other.starts_with('-') && archive.is_none() => {
                archive = Some(PathBuf::from(other))
            }
            other => return Err(format!("unknown option {other}\n\n{HELP}")),
        }
    }
    if backup && restore {
        return Err("Choose backup or restore, not both.".to_owned());
    }
    if backup && archive.is_some() {
        return Err("backup does not take an archive name.\n\n".to_owned() + HELP);
    }
    if restore && archive.is_none() {
        return Err("restore needs a backup file.\n\n".to_owned() + HELP);
    }
    if let Some(extra) = &archive
        && !backup
        && !restore
    {
        return Err(format!("unknown option {}\n\n{HELP}", extra.display()));
    }
    if (backup || restore) && to.is_some() && !backup {
        return Err("--to is only for backup.".to_owned());
    }
    if (secret_key.is_some() || without_key) && !restore {
        return Err("--secret-key and --without-key are only for restore.".to_owned());
    }
    if secret_key.is_some() && without_key {
        return Err("Choose --secret-key or --without-key, not both.".to_owned());
    }
    if api_key.is_some() && !mcp {
        return Err("--api-key is only for mcp.".to_owned());
    }
    if mcp && (backup || restore) {
        return Err("Choose mcp or backup/restore.".to_owned());
    }
    if json && !doctor {
        return Err("--json is only for doctor.".to_owned());
    }
    if doctor && (mcp || backup || restore || setup_link) {
        return Err("Run doctor on its own.".to_owned());
    }
    let ip: IpAddr = match address {
        Some(a) => a.parse().map_err(|_| format!("not an address: {a}"))?,
        None => Ipv4Addr::LOCALHOST.into(),
    };
    let port: u16 = match port {
        Some(p) => p.parse().map_err(|_| format!("not a port: {p}"))?,
        None => 8088,
    };
    Ok(Args {
        data,
        listen: SocketAddr::new(ip, port),
        proxies,
        browser,
        describe,
        setup_link,
        backup,
        restore,
        to,
        archive,
        secret_key,
        without_key,
        user,
        base,
        mcp,
        doctor,
        json,
        api_key,
        print,
    })
}

/// The log goes to `<data>/logs/twb.<date>.log` (two weeks are kept) and to the console.
fn start_log(dir: &std::path::Path) -> Result<tracing_appender::non_blocking::WorkerGuard, String> {
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("twb")
        .filename_suffix("log")
        .max_log_files(14)
        .build(dir.join("logs"))
        .map_err(|e| format!("the log file cannot be opened: {e}"))?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_ansi(false),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(false),
        )
        .init();
    Ok(guard)
}

/// Ctrl+C, or the system asks the program to end.
async fn asked_to_stop() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(windows)]
    let terminate = async {
        use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_shutdown};
        match (ctrl_break(), ctrl_close(), ctrl_shutdown()) {
            (Ok(mut a), Ok(mut b), Ok(mut c)) => {
                tokio::select! { _ = a.recv() => {}, _ = b.recv() => {}, _ = c.recv() => {} }
            }
            _ => std::future::pending().await,
        }
    };
    tokio::select! { _ = interrupt => {}, _ = terminate => {} }
}

fn data_folder(chosen: Option<PathBuf>) -> Result<PathBuf, String> {
    match chosen {
        Some(d) => Ok(d),
        None => Ok(directories::ProjectDirs::from("", "", "Time Will Bill")
            .ok_or("no home folder; give --data <folder>")?
            .data_dir()
            .to_path_buf()),
    }
}

/// Prints the link of the first setup while it is open. After the first setup, makes a one-time
/// sign-in link for an active administrator on this computer (the way back when the company
/// sign-in service cannot be reached). Who may read the data folder may run it.
async fn print_setup_link(
    data: Option<PathBuf>,
    user: Option<String>,
    base: Option<String>,
) -> Result<(), String> {
    let dir = data_folder(data)?;
    let file = dir.join(twb_core::SETUP_LINK_FILE);
    if let Ok(link) = std::fs::read_to_string(&file) {
        println!("{}", link.trim());
        return Ok(());
    }
    if !dir.join("twb.db").is_file() {
        return Err(
            "There is no setup link: the setup is done, or the program has \
             not started with this data folder yet."
                .to_owned(),
        );
    }
    close_new_files();
    let options = Options {
        data_dir: dir,
        trusted_proxies: Vec::new(),
    };
    let app = App::open(options, twb_server::areas())
        .await
        .map_err(|e| e.message)?;
    let base = base.unwrap_or_else(|| "http://127.0.0.1:8088".to_owned());
    let link = app
        .recovery_link(&base, user.as_deref())
        .await
        .map_err(|e| e.message)?;
    app.stop();
    println!("{link}");
    Ok(())
}

/// Everything that is made from here on (database, logs, files, backups) is for this user alone.
fn close_new_files() {
    #[cfg(unix)]
    // SAFETY: only sets the file mode mask of this process.
    unsafe {
        libc::umask(0o077);
    }
}

/// A running program holds the lock of its data folder until it stops or crashes. The system lets
/// go of it when the process ends, so a crash leaves no lock behind.
struct FolderLock(#[allow(dead_code)] std::fs::File);

fn lock_busy(error: &std::io::Error) -> bool {
    #[cfg(unix)]
    let unix = error.raw_os_error() == Some(libc::EWOULDBLOCK)
        || error.raw_os_error() == Some(libc::EAGAIN);
    #[cfg(not(unix))]
    let unix = false;
    #[cfg(windows)]
    let windows = matches!(error.raw_os_error(), Some(32) | Some(33));
    #[cfg(not(windows))]
    let windows = false;
    unix || windows
}

fn try_take_folder_lock(dir: &std::path::Path) -> Result<Option<FolderLock>, String> {
    let path = dir.join("twb.lock");
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let file = match options.open(&path) {
        Ok(file) => file,
        Err(e) if lock_busy(&e) => return Ok(None),
        Err(e) => return Err(format!("cannot open {}: {e}", path.display())),
    };
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: `file` is open and the call only locks its descriptor.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let e = std::io::Error::last_os_error();
            if lock_busy(&e) {
                return Ok(None);
            }
            return Err(format!("cannot lock {}: {e}", path.display()));
        }
    }
    Ok(Some(FolderLock(file)))
}

/// `twb backup`: makes a full backup archive of the data folder now. Prints its path.
async fn run_backup(data: Option<PathBuf>, to: Option<PathBuf>) -> Result<(), String> {
    close_new_files();
    let data_dir = data_folder(data)?;
    if !data_dir.join("twb.db").is_file() {
        return Err(format!(
            "No Time Will Bill office was found in {}. Check the --data folder.",
            data_dir.display()
        ));
    }
    let options = Options {
        data_dir: data_dir.clone(),
        trusted_proxies: Vec::new(),
    };
    let app = App::open(options, twb_server::areas())
        .await
        .map_err(|e| e.message)?;
    let created = twb_backup::store::create_archive(&app)
        .await
        .map_err(|e| e.message)?;
    let mut path = PathBuf::from(&created.backup_path);
    if let Some(to) = to {
        if let Some(parent) = to.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot make {}: {e}", parent.display()))?;
        }
        std::fs::copy(&path, &to).map_err(|e| format!("cannot write {}: {e}", to.display()))?;
        path = to;
    }
    app.stop();
    println!("{}", path.display());
    Ok(())
}

/// `twb restore`: puts a backup archive back into the data folder.
async fn run_restore(
    data: Option<PathBuf>,
    archive: PathBuf,
    secret_key: Option<PathBuf>,
    without_key: bool,
) -> Result<(), String> {
    close_new_files();
    let data_dir = data_folder(data)?;
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("cannot make {}: {e}", data_dir.display()))?;
    let _lock = match try_take_folder_lock(&data_dir)? {
        Some(lock) => lock,
        None => {
            return Err(
                "Time Will Bill is using this data folder now. Stop the program first, then restore."
                    .to_owned(),
            );
        }
    };
    if !archive.is_file() {
        return Err(format!("there is no file {}", archive.display()));
    }
    let secret_key_bytes = match secret_key {
        Some(path) => Some(
            std::fs::read(&path)
                .map_err(|e| format!("cannot read the secret key {}: {e}", path.display()))?,
        ),
        None => None,
    };
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "backup.zip".to_owned());
    let options = Options {
        data_dir: data_dir.clone(),
        trusted_proxies: Vec::new(),
    };
    let app = App::open(options, twb_server::areas())
        .await
        .map_err(|e| e.message)?;
    let restore_options = twb_backup::store::RestoreOptions {
        secret_key: secret_key_bytes,
        without_key,
    };
    let reply = match twb_backup::store::restore_from_file_with(
        &app,
        &name,
        &archive,
        restore_options,
        None,
    )
    .await
    {
        Ok(reply) => reply,
        Err(e) if e.code == "secret_key_mismatch" => {
            return Err(format!(
                "{}\nGive the old secret.key file with --secret-key <file>, or go on without it with --without-key.",
                e.message
            ));
        }
        Err(e) => return Err(e.message),
    };
    app.stop();
    // A backup that has people means the first setup is done: the old code is not needed.
    let _ = std::fs::remove_file(data_dir.join("setup.code"));
    let _ = std::fs::remove_file(data_dir.join(twb_core::SETUP_LINK_FILE));
    println!("{}", reply.message);
    if let Some(code) = &reply.restore_code {
        println!("One-time code for people with a second step: {code}");
        println!(
            "They sign in with their password and this code, then set up the second step again."
        );
    }
    if !reply.enter_again.is_empty() {
        println!("Enter these again: {}", reply.enter_again.join(", "));
    }
    Ok(())
}

async fn run(args: Args) -> Result<(), String> {
    close_new_files();
    let data_dir = data_folder(args.data)?;
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("cannot make {}: {e}", data_dir.display()))?;
    let _lock = match try_take_folder_lock(&data_dir)? {
        Some(lock) => lock,
        None => {
            return Err(
                "Another Time Will Bill is using this data folder. Close it first.".to_owned(),
            );
        }
    };
    let _log = start_log(&data_dir)?;
    // Listen first: a second start must not touch the database of the first.
    let listener = tokio::net::TcpListener::bind(args.listen)
        .await
        .map_err(|e| {
            format!(
                "cannot listen on {}: {e}. Is the program already running?",
                args.listen
            )
        })?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let options = Options {
        data_dir: data_dir.clone(),
        trusted_proxies: args.proxies,
    };
    let app = App::open(options, twb_server::areas())
        .await
        .map_err(|e| e.message)?;
    // Restore files that a crash left behind are not kept.
    let _ = twb_backup::store::sweep_restore_leftovers(&app, None, None).await;
    app.start();
    let shown = if address.ip().is_unspecified() {
        SocketAddr::new(Ipv4Addr::LOCALHOST.into(), address.port())
    } else {
        address
    };
    let url = format!("http://{shown}");
    tracing::info!(
        "Time Will Bill runs at {url}; data in {}",
        data_dir.display()
    );
    println!("Time Will Bill runs at {url}");
    let link = app.setup_link(&url).map_err(|e| e.message)?;
    if args.browser
        && let Err(e) = open::that_detached(link.as_deref().unwrap_or(&url))
    {
        tracing::warn!("could not open the browser: {e}");
    }
    let stopping = app.clone();
    let server = twb_core::axum::serve(
        listener,
        twb_server::site(&app).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        asked_to_stop().await;
        tracing::info!("stopping");
        stopping.stop();
    });
    tokio::select! {
        result = server => result.map_err(|e| e.to_string())?,
        // A client that does not let go must not keep the program running.
        _ = async { app.stop_requested().await; tokio::time::sleep(Duration::from_secs(10)).await } => {}
    }
    // Jobs, events and mails in hand are finished, with a time limit.
    app.shutdown().await;
    tracing::info!("stopped");
    Ok(())
}

fn sqlite_ro_uri_from_str(raw: &str) -> String {
    let encode = |s: &str| {
        s.replace('%', "%25")
            .replace(' ', "%20")
            .replace('#', "%23")
            .replace('?', "%3F")
    };
    let normalized = raw.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("//?/UNC/") {
        format!("file:////{}?mode=ro&immutable=1", encode(rest))
    } else if let Some(rest) = normalized.strip_prefix("//?/") {
        let enc = encode(rest);
        if enc.starts_with('/') {
            format!("file:{enc}?mode=ro&immutable=1")
        } else {
            format!("file:/{enc}?mode=ro&immutable=1")
        }
    } else if let Some(rest) = normalized.strip_prefix("//") {
        format!("file:////{}?mode=ro&immutable=1", encode(rest))
    } else {
        let enc = encode(&normalized);
        if enc.starts_with('/') {
            format!("file:{enc}?mode=ro&immutable=1")
        } else {
            format!("file:/{enc}?mode=ro&immutable=1")
        }
    }
}

fn sqlite_ro_uri(path: &std::path::Path) -> String {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    sqlite_ro_uri_from_str(&abs.to_string_lossy())
}

fn run_doctor(args: &Args) -> Result<bool, String> {
    let dir = data_folder(args.data.clone())?;
    let mut checks: Vec<serde_json::Value> = Vec::new();
    let mut all_ok = true;

    let push_check = |checks: &mut Vec<serde_json::Value>,
                      all_ok: &mut bool,
                      key: &str,
                      ok: bool,
                      detail: String| {
        if !ok {
            *all_ok = false;
        }
        checks.push(serde_json::json!({
            "key": key,
            "ok": ok,
            "detail": detail,
        }));
    };

    // 1. Listen address check (verify non-zero port).
    let port_ok = args.listen.port() > 0;
    push_check(
        &mut checks,
        &mut all_ok,
        "listen_address",
        port_ok,
        if port_ok {
            format!("Valid listen target: {}", args.listen)
        } else {
            format!("Invalid listen port (0): {}", args.listen)
        },
    );

    // 2. Data folder check (strictly non-mutating: never creates directories).
    match std::fs::metadata(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            push_check(
                &mut checks,
                &mut all_ok,
                "data_dir",
                true,
                format!(
                    "Data folder does not exist yet (not initialized): {}",
                    dir.display()
                ),
            );
        }
        Err(e) => {
            push_check(
                &mut checks,
                &mut all_ok,
                "data_dir",
                false,
                format!("Cannot stat data folder {}: {e}", dir.display()),
            );
        }
        Ok(meta) => {
            let is_dir = meta.is_dir();
            push_check(
                &mut checks,
                &mut all_ok,
                "data_dir",
                is_dir,
                if is_dir {
                    format!("Readable data folder: {}", dir.display())
                } else {
                    format!("Data path is not a directory: {}", dir.display())
                },
            );
        }
    }

    // 3. SQLite database read-only check (if present).
    let db_path = dir.join("twb.db");
    match std::fs::metadata(&db_path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            push_check(
                &mut checks,
                &mut all_ok,
                "database",
                true,
                "Database not created yet (first start will initialize it).".to_owned(),
            );
        }
        Err(e) => {
            push_check(
                &mut checks,
                &mut all_ok,
                "database",
                false,
                format!("Cannot stat database {}: {e}", db_path.display()),
            );
        }
        Ok(meta) => {
            if !meta.is_file() {
                push_check(
                    &mut checks,
                    &mut all_ok,
                    "database",
                    false,
                    format!("Database path is not a regular file: {}", db_path.display()),
                );
            } else {
                // Use URI immutable read-only mode so doctor never creates twb.db-shm or twb.db-wal.
                let uri = sqlite_ro_uri(&db_path);
                let flags = twb_core::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | twb_core::rusqlite::OpenFlags::SQLITE_OPEN_URI
                    | twb_core::rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
                match twb_core::rusqlite::Connection::open_with_flags(&uri, flags) {
                    Ok(conn) => {
                        let res: Result<i64, _> =
                            conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0));
                        match res {
                            Ok(count) => push_check(
                                &mut checks,
                                &mut all_ok,
                                "database",
                                true,
                                format!("SQLite readable ({count} schema objects)."),
                            ),
                            Err(e) => push_check(
                                &mut checks,
                                &mut all_ok,
                                "database",
                                false,
                                format!("SQLite query failed: {e}"),
                            ),
                        }
                    }
                    Err(e) => push_check(
                        &mut checks,
                        &mut all_ok,
                        "database",
                        false,
                        format!("Cannot open SQLite read-only: {e}"),
                    ),
                }
            }
        }
    }

    // 4. Agent-access sidecar validation (strictly non-mutating).
    match twb_core::agent_access::check_sidecar_read_only(&dir) {
        Ok(msg) => push_check(&mut checks, &mut all_ok, "agent_access", true, msg),
        Err(msg) => push_check(&mut checks, &mut all_ok, "agent_access", false, msg),
    }

    let report = serde_json::json!({
        "ok": all_ok,
        "product": "time-will-bill",
        "version": env!("TWB_BUILD_VERSION"),
        "checks": checks,
    });
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned())
        );
    } else {
        println!(
            "Time Will Bill {} doctor: {}",
            env!("TWB_BUILD_VERSION"),
            if all_ok { "OK" } else { "ISSUES FOUND" }
        );
        if let Some(arr) = report["checks"].as_array() {
            for item in arr {
                let mark = if item["ok"].as_bool() == Some(true) {
                    "OK"
                } else {
                    "FAIL"
                };
                println!(
                    "  [{mark}] {}: {}",
                    item["key"].as_str().unwrap_or(""),
                    item["detail"].as_str().unwrap_or("")
                );
            }
        }
    }
    Ok(all_ok)
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1), |k| {
        std::env::var(k).ok().filter(|v| !v.is_empty())
    }) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if let Some(text) = args.print {
        println!("{text}");
        return ExitCode::SUCCESS;
    }
    if args.doctor {
        return match run_doctor(&args) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if args.describe {
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .init();
        return match twb_core::describe::describe(twb_server::areas()) {
            Ok(v) => {
                println!("{v:#}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if args.setup_link {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        };
        return match runtime.block_on(print_setup_link(args.data, args.user, args.base)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    if args.backup {
        return match runtime.block_on(run_backup(args.data, args.to)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if args.restore {
        let archive = args.archive.unwrap_or_default();
        return match runtime.block_on(run_restore(
            args.data,
            archive,
            args.secret_key,
            args.without_key,
        )) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if args.mcp {
        close_new_files();
        let data_dir = match data_folder(args.data) {
            Ok(dir) => dir,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        };
        return match runtime.block_on(twb_mcp::cli::run(
            data_dir,
            args.api_key,
            twb_server::areas(),
        )) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    match runtime.block_on(run(args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse(list.iter().map(|s| s.to_string()), |k| {
            (k == "TWB_PORT").then(|| "9000".to_owned())
        })
    }

    #[test]
    fn the_command_line_wins_over_the_environment() {
        assert_eq!(args(&[]).unwrap().listen.to_string(), "127.0.0.1:9000");
        let a = args(&[
            "--listen",
            "0.0.0.0",
            "--port",
            "0",
            "--no-browser",
            "--data",
            "d",
        ])
        .unwrap();
        assert_eq!(
            (a.listen.to_string().as_str(), a.browser, a.data),
            ("0.0.0.0:0", false, Some(PathBuf::from("d")))
        );
        assert!(args(&["--port", "x"]).is_err());
        assert!(args(&["--port"]).is_err());
        assert!(args(&["--what"]).is_err());
    }

    #[test]
    fn sqlite_ro_uri_handles_posix_drive_unc_and_verbatim_paths() {
        assert_eq!(
            sqlite_ro_uri_from_str("/tmp/data/twb.db"),
            "file:/tmp/data/twb.db?mode=ro&immutable=1"
        );
        assert_eq!(
            sqlite_ro_uri_from_str(r"C:\Users\My Name\data\twb.db"),
            "file:/C:/Users/My%20Name/data/twb.db?mode=ro&immutable=1"
        );
        assert_eq!(
            sqlite_ro_uri_from_str(r"\\?\C:\data\twb.db"),
            "file:/C:/data/twb.db?mode=ro&immutable=1"
        );
        assert_eq!(
            sqlite_ro_uri_from_str(r"\\server\share\dir\twb.db"),
            "file:////server/share/dir/twb.db?mode=ro&immutable=1"
        );
        assert_eq!(
            sqlite_ro_uri_from_str(r"\\?\UNC\server\share\dir\twb.db"),
            "file:////server/share/dir/twb.db?mode=ro&immutable=1"
        );
    }

    #[cfg(windows)]
    #[test]
    fn sqlite_ro_uri_opens_real_windows_unc_database_if_reachable() {
        let dir = std::env::temp_dir().join(format!(
            "twb-unc-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("twb.db");
        {
            let conn = twb_core::rusqlite::Connection::open(&db).unwrap();
            conn.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")
                .unwrap();
        }
        let s = db.to_string_lossy();
        if let Some(rest) = s.strip_prefix("C:\\").or_else(|| s.strip_prefix("c:\\")) {
            let unc = format!(r"\\127.0.0.1\C$\{rest}");
            if std::path::Path::new(&unc).exists() {
                let uri = sqlite_ro_uri(std::path::Path::new(&unc));
                let flags = twb_core::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | twb_core::rusqlite::OpenFlags::SQLITE_OPEN_URI
                    | twb_core::rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
                let conn = twb_core::rusqlite::Connection::open_with_flags(&uri, flags)
                    .expect("SQLite must open four-slash UNC URI");
                let count: i64 = conn
                    .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
                    .unwrap();
                assert!(count >= 1);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
