//! The database plan: all migrations, and the one function that applies them.

use std::fmt;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, TransactionBehavior};

/// One file `migrations/<area>/NNNN_*.sql`.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub area: &'static str,
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/migrations.rs"));

#[derive(Debug)]
pub enum Error {
    Sql(rusqlite::Error),
    /// The database was written by a newer program. It is left as it is.
    Newer {
        area: String,
        version: u32,
    },
    /// Rows that point to rows that are not there.
    ForeignKeys(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Sql(e) => write!(f, "database: {e}"),
            Error::Newer { area, version } => write!(
                f,
                "this database was made by a newer version of the program ({area} {version}). Install the newer version."
            ),
            Error::ForeignKeys(t) => write!(f, "the database has rows that point to nothing: {t}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}

/// What `migrate` did.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub applied: usize,
    /// The copy made before an existing database was upgraded.
    pub safety_copy: Option<PathBuf>,
}

/// Brings the database up to the version of the program. All new files run in one transaction, so a crash
/// leaves the database as it was before. `file` is the path of the database, for the safety copy.
pub fn migrate(conn: &mut Connection, file: Option<&Path>) -> Result<Report, Error> {
    migrate_with(conn, file, MIGRATIONS)
}

/// `migrate` with a given list; the program always uses `MIGRATIONS`.
pub fn migrate_with(
    conn: &mut Connection,
    file: Option<&Path>,
    list: &[Migration],
) -> Result<Report, Error> {
    let existing: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        [],
        |r| r.get(0),
    )?;
    let done = applied(conn)?;
    for (area, version) in &done {
        if !list.iter().any(|m| m.area == area && m.version == *version) {
            return Err(Error::Newer {
                area: area.clone(),
                version: *version,
            });
        }
    }
    let pending: Vec<&Migration> = list
        .iter()
        .filter(|m| !done.iter().any(|(a, v)| a == m.area && *v == m.version))
        .collect();
    if pending.is_empty() {
        return Ok(Report::default());
    }

    let mut report = Report {
        applied: pending.len(),
        safety_copy: None,
    };
    if let (Some(file), true) = (file, existing > 0) {
        report.safety_copy = Some(safety_copy(conn, file)?);
    }

    // Tables refer to each other in circles, so the check runs at the end. The switch only works
    // outside a transaction.
    conn.pragma_update(None, "foreign_keys", false)?;
    let result = apply(conn, &pending);
    conn.pragma_update(None, "foreign_keys", true)?;
    result?;
    Ok(report)
}

fn apply(conn: &mut Connection, pending: &[&Migration]) -> Result<(), Error> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            area TEXT NOT NULL, version INTEGER NOT NULL, name TEXT NOT NULL, applied_at TEXT NOT NULL,
            PRIMARY KEY (area, version)) STRICT;",
    )?;
    for m in pending {
        tx.execute_batch(m.sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (area, version, name, applied_at)
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            (m.area, m.version, m.name),
        )?;
    }
    let broken: Vec<String> = {
        let mut q = tx.prepare("PRAGMA foreign_key_check")?;
        q.query_map([], |r| r.get::<_, String>(0))?
            .take(5)
            .collect::<Result<_, _>>()?
    };
    if !broken.is_empty() {
        return Err(Error::ForeignKeys(broken.join(", ")));
    }
    tx.commit()?;
    Ok(())
}

fn applied(conn: &Connection) -> Result<Vec<(String, u32)>, Error> {
    let there: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
        [],
        |r| r.get(0),
    )?;
    if there == 0 {
        return Ok(Vec::new());
    }
    let mut q = conn.prepare("SELECT area, version FROM schema_migrations")?;
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// `VACUUM INTO` gives a whole copy also when changes still sit in the WAL file.
fn safety_copy(conn: &Connection, file: &Path) -> Result<PathBuf, Error> {
    let stamp: String =
        conn.query_row("SELECT strftime('%Y%m%d-%H%M%S', 'now')", [], |r| r.get(0))?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut copy = file.with_file_name(format!("{name}.before-{stamp}"));
    let mut n = 1;
    while copy.exists() {
        n += 1;
        copy = file.with_file_name(format!("{name}.before-{stamp}-{n}"));
    }
    // An empty file is allowed, and it keeps the rights that it was made with.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&copy)
            .map_err(|e| Error::Sql(rusqlite::Error::ToSqlConversionFailure(Box::new(e))))?;
    }
    conn.execute("VACUUM INTO ?1", [copy.to_string_lossy().as_ref()])?;
    Ok(copy)
}

/// Table names with their column names, for `twb --describe`.
pub fn tables(conn: &Connection) -> Result<Vec<(String, Vec<String>)>, Error> {
    let names: Vec<String> = {
        let mut q = conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    let mut out = Vec::new();
    for name in names {
        let mut q = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
        let columns = q
            .query_map([&name], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        out.push((name, columns));
    }
    Ok(out)
}
