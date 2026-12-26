#![allow(clippy::type_complexity)]
//! Data of the sso area: OAuth applications and tokens, OIDC/SAML login states, external user
//! provisioning and the SCIM user helpers.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use twb_core::{
    Change, Dec4, Error, Instant, Reader, Result, Tx, User,
    auth::{self, random_token},
};
use twb_saml::{OneUseStore, PendingAuthnRequest, PendingAuthnRequestSnapshot, StoreError};

use crate::settings;

pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn random_secret() -> String {
    random_token()
}

// ---------------------------------------------------------------- OAuth applications

#[derive(Debug, Clone, Serialize)]
pub struct OAuthApp {
    pub id: i64,
    pub client_id: String,
    pub name: String,
    pub description: Option<String>,
    pub owner_user_id: i64,
    pub redirect_uris: Vec<String>,
    pub allowed_scopes: Vec<String>,
    pub grant_types: Vec<String>,
    pub is_confidential: bool,
    pub is_active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

pub struct OAuthAppRow {
    pub app: OAuthApp,
    pub client_secret_hash: Option<String>,
}

fn json_list(text: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(text).unwrap_or_default()
}

fn scope_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn app_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OAuthAppRow> {
    let redirects: String = row.get(6)?;
    let scopes: String = row.get(7)?;
    let grants: String = row.get(8)?;
    Ok(OAuthAppRow {
        client_secret_hash: row.get(1)?,
        app: OAuthApp {
            id: row.get(0)?,
            client_id: row.get(2)?,
            name: row.get(3)?,
            description: row.get(4)?,
            owner_user_id: row.get(5)?,
            redirect_uris: json_list(&redirects),
            allowed_scopes: scope_list(&scopes),
            grant_types: if grants.is_empty() {
                vec!["authorization_code".to_owned()]
            } else {
                json_list(&grants)
            },
            is_confidential: row.get(9)?,
            is_active: row.get(10)?,
            created_at: row.get(11)?,
            updated_at: row.get(12)?,
        },
    })
}

const APP_COLUMNS: &str = "id, client_secret_hash, client_id, name, description, owner_user_id,
    redirect_uris, allowed_scopes, grant_types, is_confidential, is_active, created_at, updated_at";

pub fn list_apps(r: &Reader) -> Result<Vec<OAuthApp>> {
    let mut q = r.prepare(&format!(
        "SELECT {APP_COLUMNS} FROM oauth_applications ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = q.query_map([], app_from_row)?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|row| row.app)
        .collect())
}

pub fn find_app(r: &Reader, id: i64) -> Result<Option<OAuthAppRow>> {
    Ok(r.query_row(
        &format!("SELECT {APP_COLUMNS} FROM oauth_applications WHERE id = ?1"),
        [id],
        app_from_row,
    )
    .optional()?)
}

pub fn find_app_by_client_id(r: &Reader, client_id: &str) -> Result<Option<OAuthAppRow>> {
    Ok(r.query_row(
        &format!("SELECT {APP_COLUMNS} FROM oauth_applications WHERE client_id = ?1"),
        [client_id],
        app_from_row,
    )
    .optional()?)
}

#[allow(clippy::too_many_arguments)]
pub fn create_app(
    tx: &Tx,
    owner_user_id: i64,
    name: &str,
    description: &str,
    redirect_uris: &[String],
    allowed_scopes: &str,
    is_confidential: bool,
    grant_types: &[String],
) -> Result<(OAuthApp, Option<String>)> {
    let token = random_secret();
    let client_id = format!("tt_app_{}", &token[..24.min(token.len())]);
    let plain_secret = is_confidential.then(random_secret);
    let hash = plain_secret.as_deref().map(sha256_hex);
    let now = tx.now();
    let grants = if grant_types.is_empty() {
        vec!["authorization_code".to_owned()]
    } else {
        grant_types.to_vec()
    };
    tx.execute(
        "INSERT INTO oauth_applications (client_id, client_secret_hash, name, description, owner_user_id,
             redirect_uris, allowed_scopes, grant_types, is_confidential, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?10)",
        params![
            client_id,
            hash,
            name,
            (!description.is_empty()).then_some(description),
            owner_user_id,
            serde_json::to_string(redirect_uris)?,
            allowed_scopes,
            serde_json::to_string(&grants)?,
            is_confidential,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let row =
        find_app(tx, id)?.ok_or_else(|| Error::internal("new OAuth application is missing"))?;
    tx.log(
        Change::created("oauth_application", id, &row.app.name)
            .after(&json!({"client_id": row.app.client_id, "name": row.app.name})),
    )?;
    Ok((row.app, plain_secret))
}

pub fn rotate_app_secret(tx: &Tx, id: i64) -> Result<(OAuthApp, String)> {
    let old = find_app(tx, id)?.ok_or_else(|| Error::not_found("OAuth application not found."))?;
    let plain = random_secret();
    let now = tx.now();
    tx.execute(
        "UPDATE oauth_applications SET client_secret_hash = ?1, is_confidential = 1, updated_at = ?2 WHERE id = ?3",
        params![sha256_hex(&plain), now, id],
    )?;
    let row = find_app(tx, id)?.ok_or_else(|| Error::not_found("OAuth application not found."))?;
    tx.log(
        Change::updated("oauth_application", id, &row.app.name)
            .before(
                &json!({"client_id": old.app.client_id, "confidential": old.app.is_confidential}),
            )
            .after(&json!({"client_id": row.app.client_id, "confidential": true, "rotated": true})),
    )?;
    Ok((row.app, plain))
}

pub fn delete_app(tx: &Tx, id: i64) -> Result<()> {
    let old = find_app(tx, id)?.ok_or_else(|| Error::not_found("OAuth application not found."))?;
    tx.execute(
        "DELETE FROM oauth_authorization_codes WHERE application_id = ?1",
        [id],
    )?;
    tx.execute(
        "DELETE FROM oauth_access_tokens WHERE application_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM oauth_applications WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("oauth_application", id, &old.app.name)
            .before(&json!({"client_id": old.app.client_id, "name": old.app.name})),
    )?;
    Ok(())
}

pub fn hash_client_secret(plain: &str) -> String {
    sha256_hex(plain)
}

// ---------------------------------------------------------------- Authorization codes

pub struct CodeRow {
    pub id: i64,
    pub application_id: i64,
    pub user_id: i64,
    pub redirect_uri: String,
    pub scope: String,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
}

const CODE_SECONDS: i64 = 600;

pub fn create_code(
    tx: &Tx,
    app_id: i64,
    user_id: i64,
    redirect_uri: &str,
    scope: &str,
    code_challenge: &str,
    code_challenge_method: &str,
) -> Result<String> {
    let code = random_secret();
    let now = tx.now();
    tx.execute(
        "INSERT INTO oauth_authorization_codes (code_hash, application_id, user_id, redirect_uri, scope,
             code_challenge, code_challenge_method, expires_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            sha256_hex(&code),
            app_id,
            user_id,
            redirect_uri,
            scope,
            code_challenge,
            code_challenge_method,
            now.add_seconds(CODE_SECONDS),
            now,
        ],
    )?;
    Ok(code)
}

/// Finds an unused, unexpired code of this application.
pub fn find_code(tx: &Tx, plain: &str, app_id: i64) -> Result<Option<CodeRow>> {
    let now = tx.now();
    let row: Option<(i64, i64, i64, String, String, Option<String>, Option<String>, Instant, Option<Instant>)> = tx
        .query_row(
            "SELECT id, application_id, user_id, redirect_uri, scope, code_challenge, code_challenge_method,
                    expires_at, used_at
             FROM oauth_authorization_codes WHERE code_hash = ?1 AND application_id = ?2",
            params![sha256_hex(plain), app_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                ))
            },
        )
        .optional()?;
    let Some((id, application_id, user_id, redirect_uri, scope, challenge, method, expires, used)) =
        row
    else {
        return Ok(None);
    };
    if used.is_some() || expires < now {
        return Ok(None);
    }
    Ok(Some(CodeRow {
        id,
        application_id,
        user_id,
        redirect_uri,
        scope,
        code_challenge: challenge,
        code_challenge_method: method,
    }))
}

pub fn mark_code_used(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE oauth_authorization_codes SET used_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- Access and refresh tokens

pub struct IssuedTokens {
    pub access: String,
    pub refresh: String,
    pub expires_at: Instant,
    pub refresh_expires_at: Instant,
    pub scopes: String,
}

const ACCESS_SECONDS: i64 = 3600;
const REFRESH_SECONDS: i64 = 60 * 60 * 24 * 30;

pub fn issue_tokens(tx: &Tx, app_id: i64, user_id: i64, scopes: &str) -> Result<IssuedTokens> {
    let access = format!("tto_{}", random_secret());
    let refresh = format!("ttr_{}", random_secret());
    let now = tx.now();
    let expires_at = now.add_seconds(ACCESS_SECONDS);
    let refresh_expires_at = now.add_seconds(REFRESH_SECONDS);
    tx.execute(
        "INSERT INTO oauth_access_tokens (token_hash, token_prefix, application_id, user_id, scopes,
             expires_at, refresh_token_hash, refresh_expires_at, created_at, usage_count)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)",
        params![
            auth::token_hash(tx, &access),
            &access[..8],
            app_id,
            user_id,
            scopes,
            expires_at,
            auth::token_hash(tx, &refresh),
            refresh_expires_at,
            now,
        ],
    )?;
    Ok(IssuedTokens {
        access,
        refresh,
        expires_at,
        refresh_expires_at,
        scopes: scopes.to_owned(),
    })
}

pub struct RefreshRow {
    pub id: i64,
    pub user_id: i64,
    pub scopes: String,
}

pub fn find_refresh(tx: &Tx, plain: &str, app_id: i64) -> Result<Option<RefreshRow>> {
    let candidates = token_hashes(tx, plain);
    let now = tx.now();
    let row: Option<(i64, i64, String, Option<Instant>, Option<Instant>, Option<Instant>)> = tx
        .query_row(
            "SELECT id, user_id, scopes, revoked_at, refresh_expires_at, expires_at FROM oauth_access_tokens
             WHERE application_id = ?1 AND (refresh_token_hash = ?2 OR refresh_token_hash = ?3)",
            params![app_id, &candidates.0, &candidates.1],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((id, user_id, scopes, revoked, refresh_expires, _)) = row else {
        return Ok(None);
    };
    if revoked.is_some() {
        return Ok(None);
    }
    if refresh_expires.is_some_and(|expires| expires < now) {
        return Ok(None);
    }
    Ok(Some(RefreshRow {
        id,
        user_id,
        scopes,
    }))
}

pub fn revoke_row(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE oauth_access_tokens SET revoked_at = ?1 WHERE id = ?2 AND revoked_at IS NULL",
        params![tx.now(), id],
    )?;
    Ok(())
}

/// Revokes a token or refresh token by its plain text. Returns whether a row was revoked.
pub fn revoke_token(tx: &Tx, plain: &str, app_id: Option<i64>) -> Result<bool> {
    let (access_hash, access_sha) = token_hashes(tx, plain);
    let now = tx.now();
    let changed = if plain.starts_with("tto_") {
        tx.execute(
            "UPDATE oauth_access_tokens SET revoked_at = ?1
             WHERE revoked_at IS NULL AND (token_hash = ?2 OR token_hash = ?3) AND (?4 IS NULL OR application_id = ?4)",
            params![now, access_hash, access_sha, app_id],
        )?
    } else if plain.starts_with("ttr_") {
        tx.execute(
            "UPDATE oauth_access_tokens SET revoked_at = ?1
             WHERE revoked_at IS NULL AND (refresh_token_hash = ?2 OR refresh_token_hash = ?3)
               AND (?4 IS NULL OR application_id = ?4)",
            params![now, access_hash, access_sha, app_id],
        )?
    } else {
        0
    };
    Ok(changed > 0)
}

/// The HMAC hash that core uses and the legacy plain SHA-256 hash of the old program.
fn token_hashes(r: &Reader, plain: &str) -> (String, String) {
    (auth::token_hash(r, plain), sha256_hex(plain))
}

// ---------------------------------------------------------------- Login states

pub struct LoginState {
    pub state: String,
    pub nonce: Option<String>,
    pub code_verifier: Option<String>,
    pub redirect_uri: Option<String>,
    pub next_url: Option<String>,
    pub pending_json: Option<String>,
}

const LOGIN_STATE_SECONDS: i64 = 600;

#[allow(clippy::too_many_arguments)]
pub fn save_login_state(
    tx: &Tx,
    provider: &str,
    state: &str,
    nonce: Option<&str>,
    code_verifier: Option<&str>,
    redirect_uri: Option<&str>,
    next_url: Option<&str>,
    pending_json: Option<&str>,
) -> Result<()> {
    let now = tx.now();
    tx.execute("DELETE FROM sso_login_states WHERE expires_at < ?1", [now])?;
    tx.execute(
        "INSERT INTO sso_login_states (provider, state, nonce, code_verifier, redirect_uri, next_url,
             pending_json, expires_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            provider,
            state,
            nonce,
            code_verifier,
            redirect_uri,
            next_url,
            pending_json,
            now.add_seconds(LOGIN_STATE_SECONDS),
            now,
        ],
    )?;
    Ok(())
}

pub fn take_login_state(tx: &Tx, provider: &str, state: &str) -> Result<Option<LoginState>> {
    let now = tx.now();
    let row: Option<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Instant,
    )> = tx
        .query_row(
            "SELECT state, nonce, code_verifier, redirect_uri, next_url, pending_json, expires_at
             FROM sso_login_states WHERE state = ?1 AND provider = ?2",
            params![state, provider],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()?;
    let Some((state, nonce, code_verifier, redirect_uri, next_url, pending_json, expires)) = row
    else {
        return Ok(None);
    };
    tx.execute("DELETE FROM sso_login_states WHERE state = ?1", [&state])?;
    if expires < now {
        return Ok(None);
    }
    Ok(Some(LoginState {
        state,
        nonce,
        code_verifier,
        redirect_uri,
        next_url,
        pending_json,
    }))
}

// ---------------------------------------------------------------- OIDC cache

pub fn cached_metadata(r: &Reader, issuer: &str) -> Result<Option<(Value, Option<Instant>)>> {
    let row: Option<(Option<String>, Option<Instant>)> = r
        .query_row(
            "SELECT metadata, fetched_at FROM sso_oidc_cache WHERE issuer = ?1",
            [issuer],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(text, at)| {
        text.and_then(|body| serde_json::from_str::<Value>(&body).ok())
            .map(|value| (value, at))
    }))
}

pub fn save_metadata(tx: &Tx, issuer: &str, metadata: &Value) -> Result<()> {
    tx.execute(
        "INSERT INTO sso_oidc_cache (issuer, metadata, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (issuer) DO UPDATE SET metadata = excluded.metadata, fetched_at = excluded.fetched_at",
        params![issuer, metadata.to_string(), tx.now()],
    )?;
    Ok(())
}

pub fn cached_jwks(r: &Reader, issuer: &str) -> Result<Option<(Value, Option<Instant>)>> {
    let row: Option<(Option<String>, Option<Instant>)> = r
        .query_row(
            "SELECT jwks, jwks_fetched_at FROM sso_oidc_cache WHERE issuer = ?1",
            [issuer],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(text, at)| {
        text.and_then(|body| serde_json::from_str::<Value>(&body).ok())
            .map(|value| (value, at))
    }))
}

pub fn save_jwks(tx: &Tx, issuer: &str, jwks: &Value) -> Result<()> {
    tx.execute(
        "INSERT INTO sso_oidc_cache (issuer, jwks, jwks_fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (issuer) DO UPDATE SET jwks = excluded.jwks, jwks_fetched_at = excluded.jwks_fetched_at",
        params![issuer, jwks.to_string(), tx.now()],
    )?;
    Ok(())
}

pub fn issuers_with_metadata(r: &Reader) -> Result<Vec<String>> {
    let mut q = r.prepare("SELECT issuer FROM sso_oidc_cache ORDER BY issuer")?;
    let rows = q.query_map([], |x| x.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
}

// ---------------------------------------------------------------- SAML one-use store

fn saml_prune(tx: &Tx) -> Result<()> {
    tx.execute(
        "DELETE FROM sso_saml_used WHERE expires_at < ?1",
        [tx.now()],
    )?;
    Ok(())
}

/// Records SAML one-use keys inside the current transaction. `Err(false)` means one was already used.
pub fn saml_record_keys(tx: &Tx, keys: &[(String, Instant)]) -> Result<bool> {
    saml_prune(tx)?;
    for (key, _) in keys {
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM sso_saml_used WHERE key = ?1)",
            [key],
            |x| x.get(0),
        )?;
        if exists {
            return Ok(false);
        }
    }
    for (key, expires_at) in keys {
        tx.execute(
            "INSERT INTO sso_saml_used (key, expires_at, created_at) VALUES (?1, ?2, ?3)",
            params![key, expires_at, tx.now()],
        )?;
    }
    Ok(true)
}

/// A `OneUseStore` backed by the current transaction, for `twb_saml::check_response`.
pub struct TxOneUse<'a> {
    tx: &'a Tx<'a>,
}

impl<'a> TxOneUse<'a> {
    pub fn new(tx: &'a Tx<'a>) -> Self {
        Self { tx }
    }
}

impl OneUseStore for TxOneUse<'_> {
    fn check_and_store(
        &mut self,
        key: &str,
        expires_at: std::time::SystemTime,
    ) -> std::result::Result<(), StoreError> {
        let seconds = expires_at
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let exists: bool = self
            .tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sso_saml_used WHERE key = ?1)",
                [key],
                |x| x.get(0),
            )
            .map_err(|e| StoreError::Unavailable(e.to_string()))?;
        if exists {
            return Err(StoreError::AlreadyUsed(key.to_owned()));
        }
        self.tx
            .execute(
                "INSERT INTO sso_saml_used (key, expires_at, created_at) VALUES (?1, ?2, ?3)",
                params![key, Instant::from_unix(seconds), self.tx.now()],
            )
            .map_err(|e| StoreError::Unavailable(e.to_string()))?;
        Ok(())
    }
}

// ---------------------------------------------------------------- external users

pub struct Provision {
    pub provider: String,
    pub subject: String,
    pub issuer: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub groups: Vec<String>,
    pub admin_emails: Vec<String>,
    pub admin_groups: Vec<String>,
    pub username: Option<String>,
}

pub struct Provisioned {
    pub user_id: Option<i64>,
    pub created: bool,
    pub error: Option<&'static str>,
}

pub fn provision_external_user(tx: &Tx, input: &Provision) -> Result<Provisioned> {
    let out = twb_users::external::provision_external(
        tx,
        &twb_users::external::ExternalProvision {
            provider: input.provider.clone(),
            subject: input.subject.clone(),
            issuer: input.issuer.clone(),
            email: input.email.clone(),
            full_name: input.full_name.clone(),
            groups: input.groups.clone(),
            admin_emails: input.admin_emails.clone(),
            admin_groups: input.admin_groups.clone(),
            username: input.username.clone(),
        },
    )?;
    Ok(Provisioned {
        user_id: out.user_id,
        created: out.created,
        error: out.error,
    })
}

/// The number of active administrators, optionally not counting one person.
pub fn active_admin_count(r: &Reader, exclude: Option<i64>) -> Result<i64> {
    twb_users::external::active_admin_count(r, exclude)
}

pub fn user_is_effective_admin(r: &Reader, user_id: i64) -> Result<bool> {
    twb_users::external::user_is_effective_admin(r, user_id)
}

/// True when taking admin or activity from this person leaves the program without an active admin.
pub fn would_lock_out_last_admin(
    r: &Reader,
    user_id: i64,
    remain_active: bool,
    remain_admin: bool,
) -> Result<bool> {
    twb_users::external::would_lock_out_last_admin(r, user_id, remain_active, remain_admin)
}

pub fn parse_admin_emails(text: &str) -> Vec<String> {
    text.split(',')
        .map(|e| e.trim().to_lowercase())
        .filter(|e| !e.is_empty())
        .collect()
}

pub fn parse_group_map(text: &str) -> std::collections::BTreeMap<String, String> {
    serde_json::from_str::<serde_json::Map<String, Value>>(text.trim())
        .map(|map| {
            map.into_iter()
                .filter_map(|(k, v)| {
                    v.as_str()
                        .map(|s| (k.trim().to_owned(), s.trim().to_owned()))
                })
                .filter(|(k, v)| !k.is_empty() && !v.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_id_set(text: &str) -> std::collections::BTreeSet<i64> {
    text.split(',')
        .filter_map(|part| part.trim().parse::<i64>().ok())
        .collect()
}

/// OIDC group-to-role mapping (additive by default; `sync` removes mapped roles when the group is gone).
pub fn sync_oidc_roles(
    tx: &Tx,
    user_id: i64,
    groups: &[String],
    role_map_text: &str,
    sync_mode: &str,
    never_revoke_text: &str,
) -> Result<bool> {
    let role_map = parse_group_map(role_map_text);
    if role_map.is_empty() {
        return Ok(false);
    }
    let mut target: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for group in groups {
        if let Some(role) = role_map.get(group) {
            target.insert(role.clone());
        }
    }
    let mapped: std::collections::BTreeSet<String> = role_map.values().cloned().collect();
    let target_names: Vec<String> = target.into_iter().collect();
    let mapped_names: Vec<String> = mapped.into_iter().collect();
    let never_revoke = parse_id_set(never_revoke_text).contains(&user_id);
    twb_users::external::sync_group_roles(
        tx,
        user_id,
        &target_names,
        &mapped_names,
        sync_mode.trim().eq_ignore_ascii_case("sync"),
        never_revoke,
        "OIDC group roles synced",
    )
}

// ---------------------------------------------------------------- user helpers for SCIM

pub use twb_users::external::{ScimUser, load_scim_user};

pub fn configured_admin_usernames(r: &Reader) -> Vec<String> {
    twb_users::rules::admin_usernames(r)
}

pub fn is_configured_admin_username(r: &Reader, username: &str) -> bool {
    twb_users::rules::is_configured_admin_username(r, username)
}

/// A pending SAML login snapshot saved as JSON, parsed back.
pub fn parse_pending_saml(text: &str) -> Option<PendingAuthnRequest> {
    let snapshot: PendingAuthnRequestSnapshot = serde_json::from_str(text).ok()?;
    PendingAuthnRequest::from_snapshot(snapshot).ok()
}

pub fn default_hours_dec(r: &Reader) -> Dec4 {
    Dec4::from_raw(settings::default_hours(r))
}

pub fn load_user(r: &Reader, id: i64) -> Result<Option<User>> {
    User::load(r, id)
}
