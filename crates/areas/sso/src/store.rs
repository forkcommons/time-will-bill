#![allow(clippy::type_complexity)]
//! Data of the sso area: OAuth applications and tokens, OIDC/SAML login states, external user
//! provisioning and the SCIM user helpers.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use twb_core::{
    Audience, Change, Dec4, Error, Instant, Reader, Result, Tx, User,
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

fn normalize_provisioned_username(
    username: Option<&str>,
    email: Option<&str>,
    subject: &str,
) -> String {
    if let Some(name) = username.map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_owned();
    }
    if let Some(mail) = email.filter(|m| m.contains('@'))
        && let Some((local, _)) = mail.split_once('@')
        && !local.is_empty()
    {
        return local.to_owned();
    }
    let tail: String = subject
        .chars()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!(
        "user-{}",
        if tail.is_empty() {
            "unknown".into()
        } else {
            tail
        }
    )
}

fn username_reserved(r: &Reader, username: &str) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM deleted_usernames WHERE username = ?1)",
        [username.trim().to_lowercase()],
        |x| x.get(0),
    )?)
}

fn is_event_declared(r: &Reader, name: &str) -> bool {
    r.registry().events.contains(name)
}

fn emit_user_event(tx: &Tx, name: &str, payload: Value, user_id: i64) -> Result<()> {
    if is_event_declared(tx, name) {
        tx.event_for(
            name,
            payload,
            &Audience::new().user(user_id).or_can("view_users"),
        )?;
    }
    Ok(())
}

pub fn provision_external_user(tx: &Tx, input: &Provision) -> Result<Provisioned> {
    let provider = input.provider.trim().to_lowercase();
    let subject = input.subject.trim().to_owned();
    let issuer = input.issuer.trim().to_owned();
    let email = input
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let full_name = input
        .full_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if subject.is_empty() || issuer.is_empty() {
        return Ok(Provisioned {
            user_id: None,
            created: false,
            error: Some("invalid_identity"),
        });
    }
    let username =
        normalize_provisioned_username(input.username.as_deref(), email.as_deref(), &subject);

    let find = |sql: &str, a: &str, b: &str| -> Result<Option<i64>> {
        Ok(tx.query_row(sql, params![a, b], |r| r.get(0)).optional()?)
    };
    let mut user_id: Option<i64> = find(
        "SELECT id FROM users WHERE external_issuer = ?1 AND external_subject = ?2",
        &issuer,
        &subject,
    )?;
    if user_id.is_none() && provider == "oidc" {
        user_id = find(
            "SELECT id FROM users WHERE oidc_issuer = ?1 AND oidc_sub = ?2",
            &issuer,
            &subject,
        )?;
    }
    if user_id.is_none()
        && let Some(mail) = email.as_deref()
    {
        user_id = tx
            .query_row("SELECT id FROM users WHERE email = ?1", [mail], |r| {
                r.get(0)
            })
            .optional()?;
    }
    if user_id.is_none() {
        user_id = tx
            .query_row(
                "SELECT id FROM users WHERE username = ?1",
                [&username],
                |r| r.get(0),
            )
            .optional()?;
    }

    let now = tx.now();
    let mut created = false;
    let user_id = match user_id {
        Some(id) => {
            let (provider_now, ext_issuer, ext_subject, oidc_issuer, oidc_sub, email_now, full_now): (
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
            ) = tx.query_row(
                "SELECT auth_provider, external_issuer, external_subject, oidc_issuer, oidc_sub, email, full_name
                 FROM users WHERE id = ?1",
                [id],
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
            )?;
            let mut changed = false;
            let mut next_provider = provider_now.clone();
            let mut next_ext_issuer = ext_issuer.clone();
            let mut next_ext_subject = ext_subject.clone();
            let mut next_oidc_issuer = oidc_issuer.clone();
            let mut next_oidc_sub = oidc_sub.clone();
            let mut next_email = email_now.clone();
            let mut next_full = full_now.clone();
            if provider_now != provider {
                next_provider = provider.clone();
                changed = true;
            }
            if ext_issuer.is_none() || ext_subject.is_none() {
                next_ext_issuer = Some(issuer.clone());
                next_ext_subject = Some(subject.clone());
                changed = true;
            }
            if provider == "oidc" && (oidc_issuer.is_none() || oidc_sub.is_none()) {
                next_oidc_issuer = Some(issuer.clone());
                next_oidc_sub = Some(subject.clone());
                changed = true;
            }
            if let Some(mail) = &email
                && email_now.as_deref() != Some(mail.as_str())
            {
                next_email = Some(mail.clone());
                changed = true;
            }
            if let Some(name) = &full_name
                && full_now.as_deref() != Some(name.as_str())
            {
                next_full = Some(name.clone());
                changed = true;
            }
            if changed {
                tx.execute(
                    "UPDATE users SET auth_provider = ?1, external_issuer = ?2, external_subject = ?3,
                         oidc_issuer = ?4, oidc_sub = ?5, email = ?6, full_name = ?7 WHERE id = ?8",
                    params![
                        next_provider,
                        next_ext_issuer,
                        next_ext_subject,
                        next_oidc_issuer,
                        next_oidc_sub,
                        next_email,
                        next_full,
                        id
                    ],
                )?;
                tx.log(
                    Change::updated("user", id, &username)
                        .describe(format!("{provider} sign-in updated the linked account")),
                )?;
            }
            id
        }
        None => {
            let allow = settings::optional::<bool>(tx, "allow_self_register", false)?;
            if !allow {
                return Ok(Provisioned {
                    user_id: None,
                    created: false,
                    error: Some("self_registration_disabled"),
                });
            }
            if username_reserved(tx, &username)? {
                return Ok(Provisioned {
                    user_id: None,
                    created: false,
                    error: Some("deleted_username_reserved"),
                });
            }
            let hours = settings::default_hours(tx);
            let oidc_issuer = (provider == "oidc").then_some(issuer.clone());
            let oidc_sub = (provider == "oidc").then_some(subject.clone());
            tx.execute(
                "INSERT INTO users (username, email, full_name, role, created_at, is_active, auth_provider,
                     external_issuer, external_subject, oidc_issuer, oidc_sub, standard_hours_per_day)
                 VALUES (?1, ?2, ?3, 'user', ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    username,
                    email,
                    full_name,
                    now,
                    provider,
                    issuer,
                    subject,
                    oidc_issuer,
                    oidc_sub,
                    hours
                ],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
                 SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
                params![id, now],
            )?;
            created = true;
            tx.log(
                Change::created("user", id, &username)
                    .describe(format!("{provider} sign-in created the account")),
            )?;
            emit_user_event(
                tx,
                "user.created",
                json!({"id": id, "username": username, "role": "user"}),
                id,
            )?;
            id
        }
    };

    // Admin mapping: an admin group or an admin e-mail promotes the role.
    let promote = input
        .admin_groups
        .iter()
        .any(|group| !group.is_empty() && input.groups.iter().any(|g| g == group))
        || email.as_ref().is_some_and(|mail| {
            input
                .admin_emails
                .iter()
                .any(|a| a.eq_ignore_ascii_case(mail))
        });
    if promote {
        let role: String =
            tx.query_row("SELECT role FROM users WHERE id = ?1", [user_id], |r| {
                r.get(0)
            })?;
        if role != "admin" {
            tx.execute("UPDATE users SET role = 'admin' WHERE id = ?1", [user_id])?;
            tx.log(
                Change::updated("user", user_id, &username)
                    .describe(format!("{provider} sign-in granted administrator")),
            )?;
            emit_user_event(
                tx,
                "user.updated",
                json!({"id": user_id, "username": username, "role": "admin"}),
                user_id,
            )?;
        }
    }

    Ok(Provisioned {
        user_id: Some(user_id),
        created,
        error: None,
    })
}

/// The number of active administrators, optionally not counting one person.
pub fn active_admin_count(r: &Reader, exclude: Option<i64>) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM users u WHERE u.is_active = 1 AND u.id <> ?1 AND (u.role = 'admin' OR EXISTS (
             SELECT 1 FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id
             WHERE ur.user_id = u.id AND roles.name IN ('admin', 'super_admin')))",
        [exclude.unwrap_or(-1)],
        |x| x.get(0),
    )?)
}

pub fn user_is_effective_admin(r: &Reader, user_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = ?1 AND (u.role = 'admin' OR EXISTS (
             SELECT 1 FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id
             WHERE ur.user_id = u.id AND roles.name IN ('admin', 'super_admin'))))",
        [user_id],
        |x| x.get(0),
    )?)
}

/// True when taking admin or activity from this person leaves the program without an active admin.
pub fn would_lock_out_last_admin(
    r: &Reader,
    user_id: i64,
    remain_active: bool,
    remain_admin: bool,
) -> Result<bool> {
    let is_active_admin: bool = r.query_row(
        "SELECT is_active = 1 AND (role = 'admin' OR EXISTS (
             SELECT 1 FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id
             WHERE ur.user_id = users.id AND roles.name IN ('admin', 'super_admin'))) FROM users WHERE id = ?1",
        [user_id],
        |x| x.get(0),
    )?;
    if !is_active_admin || (remain_active && remain_admin) {
        return Ok(false);
    }
    Ok(active_admin_count(r, Some(user_id))? == 0)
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
    let mut target_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for group in groups {
        if let Some(role) = role_map.get(group) {
            target_names.insert(role.clone());
        }
    }
    let mapped_names: std::collections::BTreeSet<String> = role_map.values().cloned().collect();
    let mut q = tx.prepare(
        "SELECT roles.name FROM user_roles ur JOIN roles roles ON roles.id = ur.role_id WHERE ur.user_id = ?1",
    )?;
    let current: Vec<String> = q
        .query_map([user_id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let current_set: std::collections::BTreeSet<String> = current.iter().cloned().collect();
    let mut changed = false;
    let now = tx.now();
    for name in target_names.difference(&current_set) {
        let added = tx.execute(
            "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
             SELECT ?1, id, ?3 FROM roles WHERE name = ?2",
            params![user_id, name, now],
        )?;
        if added > 0 {
            changed = true;
        }
    }
    let never_revoke = parse_id_set(never_revoke_text);
    if sync_mode.trim().eq_ignore_ascii_case("sync") && !never_revoke.contains(&user_id) {
        let removing_admin = current_set.contains("admin") || current_set.contains("super_admin");
        let keeps_admin = target_names.contains("admin") || target_names.contains("super_admin");
        let legacy_admin: String =
            tx.query_row("SELECT role FROM users WHERE id = ?1", [user_id], |r| {
                r.get(0)
            })?;
        let stays_admin = keeps_admin || legacy_admin == "admin";
        let blocked =
            removing_admin && !stays_admin && would_lock_out_last_admin(tx, user_id, true, false)?;
        for name in current_set.difference(&target_names) {
            if !mapped_names.contains(name) {
                continue;
            }
            if blocked && (name == "admin" || name == "super_admin") {
                continue;
            }
            let removed = tx.execute(
                "DELETE FROM user_roles WHERE user_id = ?1 AND role_id = (SELECT id FROM roles WHERE name = ?2)",
                params![user_id, name],
            )?;
            if removed > 0 {
                changed = true;
            }
        }
    }
    if changed {
        let username: String =
            tx.query_row("SELECT username FROM users WHERE id = ?1", [user_id], |r| {
                r.get(0)
            })?;
        tx.log(Change::updated("user", user_id, &username).describe("OIDC group roles synced"))?;
        emit_user_event(
            tx,
            "user.updated",
            json!({"id": user_id, "username": username}),
            user_id,
        )?;
    }
    Ok(changed)
}

// ---------------------------------------------------------------- user helpers for SCIM

pub struct ScimUser {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub is_active: bool,
    pub scim_external_id: Option<String>,
    pub created_at: Instant,
    pub last_login: Option<Instant>,
}

pub fn load_scim_user(r: &Reader, id: i64) -> Result<Option<ScimUser>> {
    Ok(r.query_row(
        "SELECT id, username, email, full_name, is_active, scim_external_id, created_at, last_login
         FROM users WHERE id = ?1",
        [id],
        |r| {
            Ok(ScimUser {
                id: r.get(0)?,
                username: r.get(1)?,
                email: r.get(2)?,
                full_name: r.get(3)?,
                is_active: r.get(4)?,
                scim_external_id: r.get(5)?,
                created_at: r.get(6)?,
                last_login: r.get(7)?,
            })
        },
    )
    .optional()?)
}

pub fn configured_admin_usernames(r: &Reader) -> Vec<String> {
    settings::optional::<String>(r, "admin_usernames", String::new())
        .unwrap_or_default()
        .split(',')
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

pub fn is_configured_admin_username(r: &Reader, username: &str) -> bool {
    let normalized = username.trim().to_lowercase();
    !normalized.is_empty() && configured_admin_usernames(r).contains(&normalized)
}

pub fn log_user_change(tx: &Tx, created: bool, user: &ScimUser, description: &str) -> Result<()> {
    if created {
        tx.log(
            Change::created("user", user.id, &user.username)
                .describe(description)
                .after(&json!({"username": user.username, "is_active": user.is_active})),
        )?;
        emit_user_event(
            tx,
            "user.created",
            json!({"id": user.id, "username": user.username, "role": "user"}),
            user.id,
        )?;
    } else {
        tx.log(
            Change::updated("user", user.id, &user.username)
                .describe(description)
                .after(&json!({"username": user.username, "is_active": user.is_active})),
        )?;
        emit_user_event(
            tx,
            "user.updated",
            json!({"id": user.id, "username": user.username}),
            user.id,
        )?;
    }
    Ok(())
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
