//! Sign-in: passwords (argon2id), sessions in the database, the limit on wrong tries, API keys.
//!
//! Areas that add ways to sign in (two-step, LDAP, OIDC, SAML) check the person themselves and then call
//! [`create_session`] and [`session_cookie`].

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

use argon2::Argon2;
use argon2::password_hash::{
    PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng,
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};

use crate::db::{Reader, Tx};
use crate::error::{Error, Result};
use crate::seal::hex;
use crate::time::Instant;
use crate::user::User;

pub const SESSION_COOKIE: &str = "twb_session";
/// Every change made with the cookie needs this header: other sites cannot send it.
pub const CSRF_HEADER: &str = "x-twb";
pub const MIN_PASSWORD: usize = 8;

const SESSION_SECONDS: i64 = 24 * 3600;
const REMEMBER_SECONDS: i64 = 365 * 24 * 3600;
const WINDOW_SECONDS: i64 = 60;
/// Wrong tries in a window for one name from one address.
const MAX_FAILURES: i64 = 5;
/// Wrong tries in a window from one address, for any names. Higher: an office may be behind one address.
const MAX_FAILURES_PER_ADDRESS: i64 = 30;
const DELAY_STEP_MS: i64 = 250;
const MAX_DELAY_MS: i64 = 3000;

/// Slow on purpose: call it outside `db.write` (hash first, then store).
pub fn hash_password(password: &str) -> Result<String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(Error::field("password", "Use at least 8 characters."));
    }
    if password.len() > 1024 {
        return Err(Error::field("password", "This password is too long."));
    }
    Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map(|h| h.to_string())
        .map_err(Error::internal)
}

/// Also takes the same time when there is no hash, so that names cannot be tried out by the clock.
pub fn verify_password(password: &str, hash: Option<&str>) -> bool {
    match hash.and_then(|h| PasswordHash::new(h).ok()) {
        Some(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        None => {
            let _ = Argon2::default()
                .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng));
            false
        }
    }
}

/// A long random text for links, keys and sessions.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn sha256(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

fn password_mark(hash: Option<&str>) -> String {
    sha256(hash.unwrap_or(""))[..20].to_owned()
}

/// Starts a session and returns the text for the cookie.
pub fn create_session(tx: &Tx, user_id: i64, remember: bool) -> Result<String> {
    // One place for every door that signs in without a password.
    if crate::settings::sign_in_method(tx)? == "none" && has_portal_role(tx, user_id)? {
        return Err(Error::new(
            crate::axum::http::StatusCode::UNAUTHORIZED,
            "wrong_login",
            "Invalid username or password.",
        ));
    }
    let token = random_token();
    let now = tx.now();
    let hash: Option<String> = tx.query_row(
        "SELECT password_hash FROM users WHERE id = ?1",
        [user_id],
        |r| r.get(0),
    )?;
    let life = if remember {
        REMEMBER_SECONDS
    } else {
        SESSION_SECONDS
    };
    tx.execute(
        "INSERT INTO core_sessions (token_hash, user_id, password_mark, created_at, last_seen_at, expires_at,
             remember, ip_address, user_agent) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            sha256(&token),
            user_id,
            password_mark(hash.as_deref()),
            now,
            now.add_seconds(life),
            remember,
            tx.actor().ip.map(|ip| ip.to_string()),
            tx.actor().user_agent
        ],
    )?;
    tx.execute(
        "UPDATE users SET last_login = ?1, last_seen_at = ?1 WHERE id = ?2",
        (now, user_id),
    )?;
    Ok(token)
}

fn has_portal_role(r: &Reader, user_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND role = 'client_portal')
             OR EXISTS (SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                        WHERE ur.user_id = ?1 AND ro.name = 'client_portal')",
        [user_id],
        |x| x.get(0),
    )?)
}

/// Who asks for the client portal.
#[derive(Debug, Clone, Copy)]
pub enum PortalWho {
    /// The login of the client itself: its client session, or a portal key bound to it.
    Client(i64),
    /// A person with portal access.
    Person(i64),
}

/// The client that this one speaks for, `None` when the portal is closed to them. Checked at every
/// request: the client is active, and the portal is switched on (for the login of a client: the
/// switch, user name and password of the client; for a person: their switch, and they are active).
pub fn portal_client_of(r: &Reader, who: PortalWho) -> Result<Option<i64>> {
    let (sql, id) = match who {
        PortalWho::Client(id) => (
            "SELECT id FROM clients WHERE id = ?1 AND status = 'active' AND portal_enabled = 1
                 AND portal_username IS NOT NULL AND portal_password_hash IS NOT NULL",
            id,
        ),
        PortalWho::Person(id) => (
            "SELECT c.id FROM users u JOIN clients c ON c.id = u.client_id
             WHERE u.id = ?1 AND u.is_active = 1 AND u.client_portal_enabled = 1
                 AND c.status = 'active'",
            id,
        ),
    };
    Ok(r.query_row(sql, [id], |x| x.get(0)).optional()?)
}

/// Ends the sessions of the client's own login, after a new client password or when the portal is
/// switched off. Persons with portal access only keep theirs: they follow the person's rights.
pub fn end_own_client_sessions(tx: &Tx, client_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM core_sessions WHERE kind = 'client' AND client_id = ?1 AND user_id IS NULL",
        [client_id],
    )?;
    Ok(())
}

/// Ends every client session of this client, when the client is archived or deleted.
pub fn end_client_sessions(tx: &Tx, client_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM core_sessions WHERE kind = 'client' AND client_id = ?1",
        [client_id],
    )?;
    Ok(())
}

/// The value of the `Set-Cookie` header. An empty token removes the cookie.
pub fn session_cookie(token: &str, remember: bool, https: bool) -> String {
    let mut c = format!("{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax");
    if token.is_empty() {
        c.push_str("; Max-Age=0");
    } else if remember {
        c.push_str(&format!("; Max-Age={REMEMBER_SECONDS}"));
    }
    if https {
        c.push_str("; Secure");
    }
    c
}

pub fn end_session(tx: &Tx, token: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM core_sessions WHERE token_hash = ?1",
        [sha256(token)],
    )?;
    Ok(())
}

/// Signs the person out everywhere, except the session with this cookie value.
pub fn end_sessions(tx: &Tx, user_id: i64, keep: Option<&str>) -> Result<()> {
    tx.execute(
        "DELETE FROM core_sessions WHERE user_id = ?1 AND token_hash <> ?2",
        (user_id, keep.map(sha256).unwrap_or_default()),
    )?;
    Ok(())
}

/// Who a session belongs to: an office person, or a client of the client portal.
pub(crate) enum SessionWho {
    User {
        user: Box<User>,
        touch: bool,
        created: Instant,
    },
    Client {
        client_id: i64,
        touch: bool,
    },
}

/// user, password mark, last seen, expires, password hash, active, portal only, kind, client, created.
type SessionRow = (
    Option<i64>,
    String,
    Instant,
    Instant,
    Option<String>,
    Option<bool>,
    Option<bool>,
    String,
    Option<i64>,
    Instant,
);

/// The person or client of a session, whether "last seen" is due to be written, and when the
/// session started. A client session (`kind = 'client'`) has no users row: its client id is the
/// identity.
pub(crate) fn session_user(r: &Reader, token: &str) -> Result<Option<SessionWho>> {
    let row: Option<SessionRow> = r
        .query_row(
            "SELECT s.user_id, s.password_mark, s.last_seen_at, s.expires_at, u.password_hash, u.is_active,
                    u.portal_only, s.kind, s.client_id, s.created_at
             FROM core_sessions s LEFT JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?1",
            [sha256(token)],
            |x| {
                Ok((
                    x.get(0)?,
                    x.get(1)?,
                    x.get(2)?,
                    x.get(3)?,
                    x.get(4)?,
                    x.get(5)?,
                    x.get(6)?,
                    x.get(7)?,
                    x.get(8)?,
                    x.get(9)?,
                ))
            },
        )
        .optional()?;
    let Some((user_id, mark, seen, expires, hash, active, portal_only, kind, client_id, created)) =
        row
    else {
        return Ok(None);
    };
    let now = r.now();
    if expires <= now {
        return Ok(None);
    }
    if kind == "client" {
        // A session with a person is one of a portal-only account: it lives and dies with them.
        let who = match (user_id, client_id) {
            (Some(user_id), Some(_)) if mark == password_mark(hash.as_deref()) => {
                PortalWho::Person(user_id)
            }
            (None, Some(client_id)) => PortalWho::Client(client_id),
            _ => return Ok(None),
        };
        let Some(client_id) = portal_client_of(r, who)?.filter(|id| client_id == Some(*id)) else {
            return Ok(None);
        };
        return Ok(Some(SessionWho::Client {
            client_id,
            touch: now.seconds_since(seen) > 300,
        }));
    }
    let Some(user_id) = user_id else {
        return Ok(None);
    };
    if !active.unwrap_or(false)
        || portal_only.unwrap_or(false)
        || mark != password_mark(hash.as_deref())
    {
        return Ok(None);
    }
    Ok(User::load(r, user_id)?.map(|u| SessionWho::User {
        user: Box::new(u),
        touch: now.seconds_since(seen) > 300,
        created,
    }))
}

/// Starts a session for a client of the client portal. No users row is made.
pub fn create_client_session(tx: &Tx, client_id: i64, remember: bool) -> Result<String> {
    client_session(tx, client_id, None, remember)
}

/// Starts the client session of a portal-only account: it remembers the person, so that switching
/// them off or changing their password ends it.
pub fn create_portal_person_session(
    tx: &Tx,
    user_id: i64,
    client_id: i64,
    remember: bool,
) -> Result<String> {
    client_session(tx, client_id, Some(user_id), remember)
}

fn client_session(tx: &Tx, client_id: i64, user_id: Option<i64>, remember: bool) -> Result<String> {
    let mark = match user_id {
        Some(id) => {
            let hash: Option<String> =
                tx.query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
            password_mark(hash.as_deref())
        }
        None => String::new(),
    };
    let token = random_token();
    let now = tx.now();
    let life = if remember {
        REMEMBER_SECONDS
    } else {
        SESSION_SECONDS
    };
    tx.execute(
        "INSERT INTO core_sessions (token_hash, user_id, client_id, kind, password_mark, created_at,
             last_seen_at, expires_at, remember, ip_address, user_agent)
         VALUES (?1, ?8, ?2, 'client', ?9, ?3, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            sha256(&token),
            client_id,
            now,
            now.add_seconds(life),
            remember,
            tx.actor().ip.map(|ip| ip.to_string()),
            tx.actor().user_agent,
            user_id,
            mark
        ],
    )?;
    Ok(token)
}

pub(crate) fn touch_session(tx: &Tx, token: &str, user_id: Option<i64>) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE core_sessions SET last_seen_at = ?1,
             expires_at = CASE WHEN remember = 1 THEN expires_at ELSE ?2 END WHERE token_hash = ?3",
        (now, now.add_seconds(SESSION_SECONDS), sha256(token)),
    )?;
    if let Some(user_id) = user_id {
        tx.execute(
            "UPDATE users SET last_seen_at = ?1 WHERE id = ?2",
            (now, user_id),
        )?;
    }
    Ok(())
}

/// 429 after 5 wrong tries in a minute for one name from one address, or after 30 from one address.
/// Tries from other addresses never lock a name: see [`name_delay`].
pub fn check_attempts(r: &Reader, ip: Option<IpAddr>, username: &str) -> Result<()> {
    let since = r.now().add_seconds(-WINDOW_SECONDS);
    let ip = ip.map(|i| i.to_string()).unwrap_or_default();
    let (here, address): (i64, i64) = r.query_row(
        "SELECT count(*) FILTER (WHERE username = ?3), count(*) FROM core_login_attempts
         WHERE created_at > ?1 AND ip_address = ?2",
        (since, ip, username),
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    if here >= MAX_FAILURES || address >= MAX_FAILURES_PER_ADDRESS {
        Err(Error::too_many(WINDOW_SECONDS as u64))
    } else {
        Ok(())
    }
}

/// How long to wait before a try for this name is checked: nothing for the first 5 of a minute, then
/// longer with each, at most 3 seconds. Sleep outside `db.write`.
pub fn name_delay(r: &Reader, username: &str) -> Result<Duration> {
    let since = r.now().add_seconds(-WINDOW_SECONDS);
    let count: i64 = r.query_row(
        "SELECT count(*) FROM core_login_attempts WHERE created_at > ?1 AND username = ?2",
        (since, username),
        |x| x.get(0),
    )?;
    let ms = ((count - MAX_FAILURES) * DELAY_STEP_MS).clamp(0, MAX_DELAY_MS);
    Ok(Duration::from_millis(ms as u64))
}

pub fn record_failure(tx: &Tx, ip: Option<IpAddr>, username: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO core_login_attempts (ip_address, username, created_at) VALUES (?1, ?2, ?3)",
        (
            ip.map(|i| i.to_string()).unwrap_or_default(),
            username,
            tx.now(),
        ),
    )?;
    Ok(())
}

/// Forgets one failed try after a good sign-in.
pub fn clear_login_attempt(tx: &Tx, id: i64) -> Result<()> {
    tx.execute("DELETE FROM core_login_attempts WHERE id = ?1", [id])?;
    Ok(())
}

/// The name the forgotten-password tries are counted under (they are not sign-in tries).
const FORGOT_NAME: &str = "__forgot__";
const FORGOT_WINDOW_SECONDS: i64 = 60;
const FORGOT_MAX: i64 = 5;
/// The name the browser's `/csp-report` posts are counted under.
const CSP_NAME: &str = "__csp_report__";
const CSP_WINDOW_SECONDS: i64 = 60;
const CSP_MAX: i64 = 60;

/// 429 when one address sent `max` calls of `name` in the last `window_seconds`.
pub fn check_ip_limit(
    r: &Reader,
    ip: Option<IpAddr>,
    name: &str,
    window_seconds: i64,
    max: i64,
) -> Result<()> {
    let since = r.now().add_seconds(-window_seconds);
    let address = ip.map(|i| i.to_string()).unwrap_or_default();
    let count: i64 = r.query_row(
        "SELECT count(*) FROM core_login_attempts
         WHERE created_at > ?1 AND ip_address = ?2 AND username = ?3",
        (since, address, name),
        |x| x.get(0),
    )?;
    if count >= max {
        Err(Error::too_many(window_seconds as u64))
    } else {
        Ok(())
    }
}

/// Counts one call of a limited open door for this address.
pub fn record_ip_limit(tx: &Tx, ip: Option<IpAddr>, name: &str) -> Result<()> {
    record_failure(tx, ip, name)
}

/// 429 after 5 forgotten-password asks in a minute from one address.
pub fn check_forgot_limit(r: &Reader, ip: Option<IpAddr>) -> Result<()> {
    check_ip_limit(r, ip, FORGOT_NAME, FORGOT_WINDOW_SECONDS, FORGOT_MAX)
}

pub fn record_forgot_attempt(tx: &Tx, ip: Option<IpAddr>) -> Result<()> {
    record_ip_limit(tx, ip, FORGOT_NAME)
}

/// 429 after 60 Content-Security-Policy reports in a minute from one address.
pub fn check_csp_limit(r: &Reader, ip: Option<IpAddr>) -> Result<()> {
    check_ip_limit(r, ip, CSP_NAME, CSP_WINDOW_SECONDS, CSP_MAX)
}

pub fn record_csp_report(tx: &Tx, ip: Option<IpAddr>) -> Result<()> {
    record_ip_limit(tx, ip, CSP_NAME)
}

/// Makes an API key `tt_...`. Only its hash is stored: show the text once.
pub fn create_api_token(
    tx: &Tx,
    user_id: i64,
    name: &str,
    scopes: &[&str],
    expires_at: Option<Instant>,
) -> Result<(i64, String)> {
    let token = format!("tt_{}", &random_token()[..32]);
    tx.execute(
        "INSERT INTO api_tokens (name, token_hash, token_prefix, user_id, scopes, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![name, token_hash(tx, &token), &token[..8], user_id, scopes.join(","), tx.now(), expires_at],
    )?;
    Ok((tx.last_insert_rowid(), token))
}

/// How API keys and OAuth access tokens are stored.
pub fn token_hash(r: &Reader, token: &str) -> String {
    r.shared
        .sealer
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .mac(token)
}

/// When a key made by an app sign-in ends. Days come from `api_token_default_expiry_days` (default
/// 90); 0 means no end.
pub fn app_token_expiry(r: &Reader) -> Option<Instant> {
    let days = if r
        .registry()
        .settings
        .contains_key("api_token_default_expiry_days")
    {
        r.setting::<i64>("api_token_default_expiry_days")
            .unwrap_or(90)
    } else {
        90
    };
    if days > 0 {
        Some(r.now().add_seconds(days.saturating_mul(86_400)))
    } else {
        None
    }
}

/// The scope rules of the old program: `admin:all`, `*`, the scope itself, or `read:*` for `read:x`.
pub fn scope_allows(scopes: &str, wanted: &str) -> bool {
    let resource = wanted.split_once(':').map(|(kind, _)| format!("{kind}:*"));
    scopes
        .split(',')
        .map(str::trim)
        .any(|s| s == "admin:all" || s == "*" || s == wanted || Some(s) == resource.as_deref())
}

pub(crate) struct KeyUser {
    /// The office person of the key. `None` for a key of the client portal.
    pub user: Option<User>,
    /// `Some` when the key belongs to a client of the client portal.
    pub client_id: Option<i64>,
    pub scopes: String,
    /// `None` for an OAuth access token.
    pub key_id: Option<i64>,
}

fn address_allowed(list: &str, ip: Option<IpAddr>) -> bool {
    let entries: Vec<&str> = list
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if entries.is_empty() {
        return true;
    }
    let Some(ip) = ip else { return false };
    entries.iter().any(|e| {
        e.parse::<IpAddr>().is_ok_and(|a| a == ip)
            || e.parse::<ipnet::IpNet>().is_ok_and(|n| n.contains(&ip))
    })
}

/// `None`: unknown, switched off, past its end, from a wrong address, or of a person who may not sign in.
/// A key with a client (or of a portal-only account) is a client identity: closed unless the door is open
/// to clients.
pub(crate) fn key_user(r: &Reader, token: &str, ip: Option<IpAddr>) -> Result<Option<KeyUser>> {
    let hashes = (token_hash(r, token), sha256(token));
    let now = r.now();
    // The key's row: key id, user id, the client it is bound to, and its scopes.
    let found: Option<(Option<i64>, i64, Option<i64>, String)> = if token.starts_with("tto_") {
        r.query_row(
            "SELECT NULL, user_id, NULL, scopes FROM oauth_access_tokens
             WHERE token_hash IN (?1, ?2) AND revoked_at IS NULL AND expires_at > ?3",
            (&hashes.0, &hashes.1, now),
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )
        .optional()?
    } else {
        type TokenRow = (i64, i64, Option<i64>, Option<String>, Option<String>);
        let row: Option<TokenRow> = r
            .query_row(
                "SELECT id, user_id, client_id, scopes, ip_whitelist FROM api_tokens
                 WHERE token_hash IN (?1, ?2) AND is_active = 1
                   AND (expires_at IS NULL OR expires_at > ?3)",
                (&hashes.0, &hashes.1, now),
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
            )
            .optional()?;
        row.filter(|(_, _, _, _, list)| address_allowed(list.as_deref().unwrap_or(""), ip))
            .map(|(id, user, client, scopes, _)| {
                (Some(id), user, client, scopes.unwrap_or_default())
            })
    };
    let Some((key_id, user_id, bound_client, scopes)) = found else {
        return Ok(None);
    };
    let (active, portal_only): (bool, bool) = r.query_row(
        "SELECT is_active = 1, portal_only FROM users WHERE id = ?1",
        [user_id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    if !active {
        return Ok(None);
    }
    let client_active = |id: i64| -> Result<bool> {
        let found: Option<bool> = r
            .query_row(
                "SELECT status = 'active' FROM clients WHERE id = ?1",
                [id],
                |x| x.get(0),
            )
            .optional()?;
        Ok(found == Some(true))
    };
    if let Some(client_id) = bound_client {
        if !client_active(client_id)? {
            return Ok(None);
        }
        return Ok(Some(KeyUser {
            user: None,
            client_id: Some(client_id),
            scopes,
            key_id,
        }));
    }
    let Some(user) = User::load(r, user_id)? else {
        return Ok(None);
    };
    let hidden_portal_role = user.roles.iter().any(|role| role == "client_portal");
    if portal_only || hidden_portal_role {
        let Some(client_id) = portal_client_of(r, PortalWho::Person(user.id))? else {
            return Ok(None);
        };
        return Ok(Some(KeyUser {
            user: None,
            client_id: Some(client_id),
            scopes,
            key_id,
        }));
    }
    Ok(Some(KeyUser {
        user: Some(user),
        client_id: None,
        scopes,
        key_id,
    }))
}

/// Per-minute and per-hour limits of API calls for each key. The defaults are those of the old
/// program; the settings `api_token_rate_limit_per_minute` and `api_token_rate_limit_per_hour` can
/// change them when the area `apikeys` declares them.
pub fn api_rate_limits(r: &crate::db::Reader) -> (usize, usize) {
    let get = |key: &str, default: usize| -> usize {
        if !r.registry().settings.contains_key(key) {
            return default;
        }
        r.setting::<i64>(key)
            .ok()
            .map(|v| v.max(1) as usize)
            .unwrap_or(default)
    };
    (
        get("api_token_rate_limit_per_minute", 100),
        get("api_token_rate_limit_per_hour", 1000),
    )
}

/// 100 calls a minute and 1000 an hour for each key by default, as the old program.
#[derive(Default)]
pub(crate) struct RateLimit(Mutex<HashMap<i64, Vec<i64>>>);

impl RateLimit {
    pub fn take(&self, key: i64, now: Instant, per_minute: usize, per_hour: usize) -> Result<()> {
        let now = now.unix();
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let calls = all.entry(key).or_default();
        calls.retain(|t| *t > now - 3600);
        if calls.len() >= per_hour || calls.iter().filter(|t| **t > now - 60).count() >= per_minute
        {
            return Err(Error::too_many(60));
        }
        calls.push(now);
        Ok(())
    }
}

/// One existing account, as the sign-in rules see it.
pub struct AccountSignIn<'a> {
    pub user_id: i64,
    pub password_hash: Option<&'a str>,
    pub is_active: bool,
    pub auth_provider: &'a str,
    pub two_factor_enabled: bool,
    pub is_admin: bool,
}

/// What the shared sign-in rules say about an account that offered a local password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInOutcome {
    /// Not allowed: disabled, outside account, company sign-in only, or wrong password.
    Refused,
    /// The password is right and the second step of sign-in is on. No session before its code.
    SecondStep,
    /// The second step code was wrong.
    WrongCode,
    /// All checks passed.
    SignedIn,
}

/// Check the second step of sign-in through the registry hook. `false`: wrong code.
pub async fn check_second_step_code(app: &crate::App, user_id: i64, code: &str) -> Result<bool> {
    let Some(check) = app.registry().second_step else {
        return Err(Error::new(
            crate::axum::http::StatusCode::NOT_IMPLEMENTED,
            "not_available",
            "This program cannot check the second step yet. Ask your office administrator.",
        ));
    };
    let code = code.to_owned();
    app.write(move |tx| check(tx, user_id, &code)).await
}

/// The rules of the office sign-in, shared by the office door and the client page door:
/// - company sign-in only (`oidc`, `saml`, `ldap`) never opens a session with a local password;
/// - a disabled account is refused;
/// - an account from outside (`auth_provider` not `local`) never signs in with a local password;
/// - `none` signs in a person without a password (an administrator still needs one);
/// - with two-step sign-in the code is checked through the registry hook before the sign-in is
///   right (`SecondStep` when no code was sent).
pub async fn check_account_sign_in(
    app: &crate::App,
    method: &str,
    account: &AccountSignIn<'_>,
    password: &str,
    code: Option<&str>,
) -> Result<SignInOutcome> {
    if !account.is_active {
        return Ok(SignInOutcome::Refused);
    }
    if method == "none" {
        let id = account.user_id;
        if app.read(move |r| has_portal_role(r, id)).await? {
            return Ok(SignInOutcome::Refused);
        }
        if account.is_admin {
            let hash = account.password_hash.map(str::to_owned);
            let password = password.to_owned();
            let right =
                tokio::task::spawn_blocking(move || verify_password(&password, hash.as_deref()))
                    .await
                    .map_err(Error::internal)?;
            if !right {
                return Ok(SignInOutcome::Refused);
            }
        }
    } else {
        if !matches!(method, "local" | "both" | "all") {
            return Ok(SignInOutcome::Refused);
        }
        if account.auth_provider != "local" {
            return Ok(SignInOutcome::Refused);
        }
        let hash = account.password_hash.map(str::to_owned);
        let password = password.to_owned();
        let right =
            tokio::task::spawn_blocking(move || verify_password(&password, hash.as_deref()))
                .await
                .map_err(Error::internal)?;
        if !right {
            return Ok(SignInOutcome::Refused);
        }
    }
    if !account.two_factor_enabled {
        return Ok(SignInOutcome::SignedIn);
    }
    let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(SignInOutcome::SecondStep);
    };
    if check_second_step_code(app, account.user_id, code).await? {
        Ok(SignInOutcome::SignedIn)
    } else {
        Ok(SignInOutcome::WrongCode)
    }
}

/// An API key of a token door that takes its client from the key, checked with the rules of the
/// API doors: active, not expired, address whitelist, active person or client, and the rate
/// limit and usage count when a limit is taken here.
pub struct PortalKey {
    pub key_id: Option<i64>,
    /// The client when the key is bound to one (or belongs to a portal-only account).
    pub client_id: Option<i64>,
    pub scopes: String,
    /// True for a key of an office person, which may name a client only with `admin:all`.
    pub office_user: bool,
}

/// Check a portal API token with the same rules as the API doors. `take_limit` takes one call
/// from the key's rate limit and counts the use.
pub async fn check_portal_key(
    app: &crate::App,
    token: &str,
    ip: Option<IpAddr>,
    take_limit: bool,
) -> Result<Option<PortalKey>> {
    let token = token.to_owned();
    let key = app.read(move |r| key_user(r, &token, ip)).await?;
    let Some(key) = key else {
        return Ok(None);
    };
    if take_limit && let Some(id) = key.key_id {
        let limits = app.read(|r| Ok(api_rate_limits(r))).await?;
        let now = app.now();
        app.limit().take(id, now, limits.0, limits.1)?;
        app.write(move |tx| {
            tx.execute(
                "UPDATE api_tokens SET last_used_at = ?1, usage_count = usage_count + 1 WHERE id = ?2",
                (now, id),
            )?;
            Ok(())
        })
        .await?;
    }
    Ok(Some(PortalKey {
        key_id: key.key_id,
        client_id: key.client_id,
        scopes: key.scopes,
        office_user: key.user.is_some(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_follow_the_old_rules() {
        assert!(scope_allows("read:projects", "read:projects"));
        assert!(scope_allows("write:x, read:*", "read:users"));
        assert!(scope_allows("admin:all", "write:users"));
        assert!(!scope_allows("read:projects", "write:projects"));
        assert!(!scope_allows("", "read:users"));
    }

    #[test]
    fn a_key_can_be_limited_to_addresses() {
        let ip = "192.0.2.7".parse().ok();
        assert!(address_allowed("", None));
        assert!(address_allowed("192.0.2.7", ip));
        assert!(address_allowed("198.51.100.1, 192.0.2.0/24", ip));
        assert!(!address_allowed("198.51.100.1", ip));
        assert!(!address_allowed("192.0.2.0/24", None));
    }

    #[test]
    fn passwords_are_checked_against_their_hash() {
        let hash = hash_password("a-test-password").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("a-test-password", Some(&hash)));
        assert!(!verify_password("another-password", Some(&hash)));
        assert!(!verify_password("a-test-password", None));
        assert!(hash_password("short").is_err());
    }

    #[test]
    fn the_cookie_has_the_safe_flags() {
        let c = session_cookie("abc", false, true);
        assert!(
            c.contains("HttpOnly")
                && c.contains("SameSite=Lax")
                && c.contains("Secure")
                && !c.contains("Max-Age")
        );
        assert!(!session_cookie("abc", true, false).contains("Secure"));
        assert!(session_cookie("", false, false).contains("Max-Age=0"));
    }
}
