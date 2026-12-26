//! Small helpers over the monitoring tables: state values, random hex ids, the install id.

use rand::RngCore;
use rusqlite::{Connection, OptionalExtension, params};
use twb_core::Result;

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn random_hex(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex(&bytes)
}

pub fn get_state(c: &Connection, key: &str) -> Result<Option<String>> {
    Ok(c.query_row(
        "SELECT value FROM monitoring_state WHERE key = ?1",
        [key],
        |x| x.get(0),
    )
    .optional()?)
}

pub fn set_state(c: &Connection, key: &str, value: &str) -> Result<()> {
    c.execute(
        "INSERT INTO monitoring_state (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// The random id of this installation, made once and kept. `install_id_attr` puts it on spans.
pub fn ensure_install_id(c: &Connection) -> Result<String> {
    if let Some(found) = get_state(c, "install_id")?
        && !found.is_empty()
    {
        return Ok(found);
    }
    let id = random_hex(16);
    c.execute(
        "INSERT OR IGNORE INTO monitoring_state (key, value) VALUES ('install_id', ?1)",
        [&id],
    )?;
    Ok(get_state(c, "install_id")?
        .filter(|v| !v.is_empty())
        .unwrap_or(id))
}

/// The moment the counters started, kept for the `startTimeUnixNano` of OTLP data points.
pub fn ensure_started_at(c: &Connection, now: twb_core::Instant) -> Result<twb_core::Instant> {
    if let Some(found) = get_state(c, "started_at")?
        && let Ok(parsed) = twb_core::Instant::parse(&found)
    {
        return Ok(parsed);
    }
    set_state(c, "started_at", &now.to_string())?;
    Ok(now)
}
