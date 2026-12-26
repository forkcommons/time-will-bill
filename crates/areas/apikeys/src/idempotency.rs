//! Idempotency keys for API write retries, as `app/utils/api_idempotency.py`.
//!
//! A key belongs to one API key, one scope and one `Idempotency-Key` header, and to one method,
//! path and body. Its first reply is kept for 24 hours and sent again when the same call comes
//! back. A second equal call while the first runs gets 409; the same key with another request
//! gets 422. Errors are not kept.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Value, json};
use twb_core::registry::IdempotencyStart;
use twb_core::{Reader, Result, Tx};

pub const TTL_SECONDS: i64 = 24 * 3600;
pub const MAX_KEY_LEN: usize = 128;
pub const SCOPE_POST_TIME_ENTRY: &str = "post:time_entries";
/// A reserved key whose handler never finished is free again after this many seconds.
const STALE_RESERVATION_SECONDS: i64 = 300;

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

/// The saved request and reply of one key, in `response_body`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Envelope {
    method: String,
    path: String,
    body: String,
    reply: Value,
}

fn parse_envelope(text: &str) -> Option<Envelope> {
    serde_json::from_str(text).ok()
}

/// Reserves the key for this call, or says what happened before:
/// - the same method, path and body with a saved success: replay it;
/// - the same key with another method, path or body: 422;
/// - an equal call still running: 409;
/// - nothing before, or a reservation left by a crash: the handler runs now.
pub fn begin(
    tx: &Tx,
    api_token_id: i64,
    scope: &str,
    key: &str,
    method: &str,
    path: &str,
    body_hash: &str,
) -> Result<IdempotencyStart> {
    let now = tx.now();
    let cutoff = now.add_seconds(-TTL_SECONDS);
    let key_hash = hash_key(key);
    tx.execute(
        "DELETE FROM api_idempotency_keys
         WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3 AND created_at < ?4",
        (api_token_id, scope, &key_hash, cutoff),
    )?;
    let row: Option<(i64, String, twb_core::Instant)> = tx
        .query_row(
            "SELECT response_status, response_body, created_at FROM api_idempotency_keys
             WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3",
            (api_token_id, scope, &key_hash),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((status, body, created_at)) = row {
        if status == 0 {
            let stale = created_at < now.add_seconds(-STALE_RESERVATION_SECONDS);
            if !stale {
                return Ok(IdempotencyStart::Conflict);
            }
            tx.execute(
                "DELETE FROM api_idempotency_keys
                 WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3",
                (api_token_id, scope, &key_hash),
            )?;
        } else {
            match parse_envelope(&body) {
                Some(envelope)
                    if envelope.method == method
                        && envelope.path == path
                        && envelope.body == body_hash =>
                {
                    return Ok(IdempotencyStart::Replay(
                        u16::try_from(status).unwrap_or(200),
                        envelope.reply,
                    ));
                }
                Some(_) => return Ok(IdempotencyStart::Mismatch),
                None => {
                    tx.execute(
                        "DELETE FROM api_idempotency_keys
                         WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3",
                        (api_token_id, scope, &key_hash),
                    )?;
                }
            }
        }
    }
    let placeholder = Envelope {
        method: method.to_owned(),
        path: path.to_owned(),
        body: body_hash.to_owned(),
        reply: Value::Null,
    };
    tx.execute(
        "INSERT INTO api_idempotency_keys
             (api_token_id, scope, key_hash, response_status, response_body, created_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5)",
        (
            api_token_id,
            scope,
            &key_hash,
            serde_json::to_string(&placeholder)?,
            now,
        ),
    )?;
    Ok(IdempotencyStart::Proceed)
}

/// Keeps the successful reply of a reserved key for 24 hours.
pub fn finish(
    tx: &Tx,
    api_token_id: i64,
    scope: &str,
    key: &str,
    status_code: u16,
    reply: &Value,
) -> Result<()> {
    let key_hash = hash_key(key);
    let current: Option<String> = tx
        .query_row(
            "SELECT response_body FROM api_idempotency_keys
             WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3 AND response_status = 0",
            (api_token_id, scope, &key_hash),
            |row| row.get(0),
        )
        .optional()?;
    let Some(text) = current else {
        return Ok(());
    };
    let mut envelope = parse_envelope(&text).unwrap_or(Envelope {
        method: String::new(),
        path: String::new(),
        body: String::new(),
        reply: Value::Null,
    });
    envelope.reply = reply.clone();
    tx.execute(
        "UPDATE api_idempotency_keys SET response_status = ?1, response_body = ?2
         WHERE api_token_id = ?3 AND scope = ?4 AND key_hash = ?5 AND response_status = 0",
        (
            i64::from(status_code),
            serde_json::to_string(&envelope)?,
            api_token_id,
            scope,
            &key_hash,
        ),
    )?;
    Ok(())
}

/// Frees a reserved key after a failed handler.
pub fn abort(tx: &Tx, api_token_id: i64, scope: &str, key: &str) -> Result<()> {
    let key_hash = hash_key(key);
    tx.execute(
        "DELETE FROM api_idempotency_keys
         WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3 AND response_status = 0",
        (api_token_id, scope, &key_hash),
    )?;
    Ok(())
}

/// Removes the saved replies older than 24 hours. Safe to call at any time.
pub fn cleanup(tx: &Tx) -> Result<usize> {
    let cutoff = tx.now().add_seconds(-TTL_SECONDS);
    Ok(tx.execute(
        "DELETE FROM api_idempotency_keys WHERE created_at < ?1",
        [cutoff],
    )?)
}

/// Reads a saved reply for a test: status and the reply value.
pub fn lookup(
    r: &Reader,
    api_token_id: i64,
    scope: &str,
    key: &str,
    method: &str,
    path: &str,
    body_hash: &str,
) -> Result<Option<(u16, Value)>> {
    let cutoff = r.now().add_seconds(-TTL_SECONDS);
    let row: Option<(i64, String, twb_core::Instant)> = r
        .query_row(
            "SELECT response_status, response_body, created_at FROM api_idempotency_keys
             WHERE api_token_id = ?1 AND scope = ?2 AND key_hash = ?3",
            (api_token_id, scope, hash_key(key)),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(row.and_then(|(status, body, created_at)| {
        if status == 0 || created_at < cutoff {
            return None;
        }
        parse_envelope(&body).and_then(|envelope| {
            (envelope.method == method && envelope.path == path && envelope.body == body_hash)
                .then(|| (u16::try_from(status).unwrap_or(200), envelope.reply))
        })
    }))
}

/// [`begin`] as the core route guard uses it.
pub fn begin_hook(
    tx: &Tx,
    api_token_id: i64,
    scope: &str,
    key: &str,
    method: &str,
    path: &str,
    body_hash: &str,
) -> Result<IdempotencyStart> {
    begin(tx, api_token_id, scope, key, method, path, body_hash)
}

/// [`finish`] as the core route guard uses it.
pub fn finish_hook(
    tx: &Tx,
    api_token_id: i64,
    scope: &str,
    key: &str,
    status_code: u16,
    reply: &Value,
) -> Result<()> {
    finish(tx, api_token_id, scope, key, status_code, reply)
}

/// [`abort`] as the core route guard uses it.
pub fn abort_hook(tx: &Tx, api_token_id: i64, scope: &str, key: &str) -> Result<()> {
    abort(tx, api_token_id, scope, key)
}

/// A saved reply in the old shape, for code that reads one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredReply {
    pub status_code: u16,
    pub body: String,
}

/// `replay_response`: the JSON of a saved reply, also when it is only text.
pub fn replay(reply: &StoredReply) -> Value {
    serde_json::from_str(&reply.body).unwrap_or_else(|_| json!({"message": reply.body.clone()}))
}
