//! Idempotency keys for API write retries, as `app/utils/api_idempotency.py`.
//!
//! A key belongs to one API key, one scope and one `Idempotency-Key` header. Its first reply is kept
//! for 24 hours and sent again when the same key comes back. `POST /api/v1/time-entries` uses the
//! scope `post:time_entries`.

use sha2::{Digest, Sha256};
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Value, json};
use twb_core::{Reader, Result, Tx};

pub const TTL_SECONDS: i64 = 24 * 3600;
pub const MAX_KEY_LEN: usize = 128;
pub const SCOPE_POST_TIME_ENTRY: &str = "post:time_entries";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `_hash_key`: sha256 hex of the header text.
pub fn hash_key(raw: &str) -> String {
    hex(&Sha256::digest(raw.as_bytes()))
}

/// `normalize_idempotency_key`: trimmed, not empty, at most 128 letters. `None`: no usable key.
pub fn normalize_key(header_value: Option<&str>) -> Option<String> {
    let text = header_value?.trim();
    if text.is_empty() || text.chars().count() > MAX_KEY_LEN {
        return None;
    }
    Some(text.to_owned())
}

/// A saved reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredReply {
    pub status_code: u16,
    pub body: String,
}

/// `lookup_idempotent_response`: the saved reply, when it is younger than 24 hours.
pub fn lookup(
    r: &Reader,
    api_token_id: i64,
    scope: &str,
    key: &str,
) -> Result<Option<StoredReply>> {
    let now = r.now();
    let cutoff = now.add_seconds(-TTL_SECONDS);
    let row: Option<(i64, String, twb_core::Instant)> = r
        .query_row(
            "SELECT response_status, response_body, created_at FROM api_idempotency_keys
             WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3",
            (api_token_id, scope, hash_key(key)),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(row.and_then(|(status, body, created_at)| {
        (created_at >= cutoff).then(|| StoredReply {
            status_code: u16::try_from(status).unwrap_or(0),
            body,
        })
    }))
}

/// `store_idempotent_response`: keeps a reply for 24 hours. An expired row with the same key is
/// replaced; a fresh row keeps its first reply.
pub fn store(
    tx: &Tx,
    api_token_id: i64,
    scope: &str,
    key: &str,
    status_code: u16,
    body: &Value,
) -> Result<()> {
    let now = tx.now();
    let cutoff = now.add_seconds(-TTL_SECONDS);
    let key_hash = hash_key(key);
    tx.execute(
        "DELETE FROM api_idempotency_keys
         WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3 AND created_at < ?4",
        (api_token_id, scope, &key_hash, cutoff),
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO api_idempotency_keys
             (api_token_id, scope, key_hash, response_status, response_body, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            api_token_id,
            scope,
            &key_hash,
            i64::from(status_code),
            serde_json::to_string(body)?,
            now,
        ),
    )?;
    Ok(())
}

/// `replay_response`: the JSON of a saved reply, also when it is only text.
pub fn replay(reply: &StoredReply) -> Value {
    serde_json::from_str(&reply.body).unwrap_or_else(|_| json!({"message": reply.body.clone()}))
}

/// Removes the saved replies older than 24 hours. Safe to call at any time.
pub fn cleanup(tx: &Tx) -> Result<usize> {
    let cutoff = tx.now().add_seconds(-TTL_SECONDS);
    Ok(tx.execute(
        "DELETE FROM api_idempotency_keys WHERE created_at < ?1",
        [cutoff],
    )?)
}

/// [`lookup`] as the core route guard uses it: status and saved body.
pub fn lookup_raw(
    r: &Reader,
    api_token_id: i64,
    scope: &str,
    key: &str,
) -> Result<Option<(u16, String)>> {
    Ok(lookup(r, api_token_id, scope, key)?.map(|reply| (reply.status_code, reply.body)))
}

/// [`store`] as the core route guard uses it.
pub fn store_json(
    tx: &Tx,
    api_token_id: i64,
    scope: &str,
    key: &str,
    status_code: u16,
    body: &serde_json::Value,
) -> Result<()> {
    store(tx, api_token_id, scope, key, status_code, body)
}
