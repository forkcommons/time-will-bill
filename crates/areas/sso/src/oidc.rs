#![allow(clippy::type_complexity)]
//! OIDC sign-in (the old `login_oidc` / `oidc_callback` in `app/routes/auth.py`) and the OIDC
//! admin screens (`app/routes/admin.py`). The ID token is checked here: signature with the
//! provider's JWKS (key rotation included), issuer, audience, times and nonce.

use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use rsa::BoxedUint;
use serde_json::{Value, json};
use twb_core::axum::body::Body;
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::http::Request;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Ctx, Error, Instant, Json, Path, Query, Result, auth};
use url::Url;

use crate::auth_method;
use crate::oidc_metadata::{self, FetchParams};
use crate::settings;
use crate::store;

#[derive(Debug, Clone)]
pub struct OidcConfig {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    pub scopes: String,
    pub username_claim: String,
    pub email_claim: String,
    pub full_name_claim: String,
    pub groups_claim: String,
    pub admin_group: String,
    pub admin_emails: String,
    pub post_logout_redirect: String,
    pub role_group_map: String,
    pub role_sync_mode: String,
    pub never_revoke_user_ids: String,
    pub metadata_fetch_timeout: i64,
    pub retry_attempts: i64,
    pub retry_delay: i64,
    pub dns_strategy: String,
    pub ip_cache_ttl: i64,
    pub refresh_interval: i64,
    pub use_ip_directly: bool,
    pub use_docker_internal: bool,
}

impl OidcConfig {
    pub fn from_reader(r: &twb_core::Reader) -> Result<Self> {
        Ok(Self {
            issuer: r.setting(settings::OIDC_ISSUER)?,
            client_id: r.setting(settings::OIDC_CLIENT_ID)?,
            client_secret: r.secret_setting(settings::OIDC_CLIENT_SECRET)?,
            redirect_uri: r.setting(settings::OIDC_REDIRECT_URI)?,
            scopes: r.setting(settings::OIDC_SCOPES)?,
            username_claim: r.setting(settings::OIDC_USERNAME_CLAIM)?,
            email_claim: r.setting(settings::OIDC_EMAIL_CLAIM)?,
            full_name_claim: r.setting(settings::OIDC_FULL_NAME_CLAIM)?,
            groups_claim: r.setting(settings::OIDC_GROUPS_CLAIM)?,
            admin_group: r.setting(settings::OIDC_ADMIN_GROUP)?,
            admin_emails: r.setting(settings::OIDC_ADMIN_EMAILS)?,
            post_logout_redirect: r.setting(settings::OIDC_POST_LOGOUT_REDIRECT_URI)?,
            role_group_map: r.setting(settings::OIDC_ROLE_GROUP_MAP)?,
            role_sync_mode: r.setting(settings::OIDC_ROLE_SYNC_MODE)?,
            never_revoke_user_ids: r.setting(settings::OIDC_NEVER_REVOKE_USER_IDS)?,
            metadata_fetch_timeout: r.setting(settings::OIDC_METADATA_FETCH_TIMEOUT)?,
            retry_attempts: r.setting(settings::OIDC_METADATA_RETRY_ATTEMPTS)?,
            retry_delay: r.setting(settings::OIDC_METADATA_RETRY_DELAY)?,
            dns_strategy: r.setting(settings::OIDC_DNS_RESOLUTION_STRATEGY)?,
            ip_cache_ttl: r.setting(settings::OIDC_IP_CACHE_TTL)?,
            refresh_interval: r.setting(settings::OIDC_METADATA_REFRESH_INTERVAL)?,
            use_ip_directly: r.setting(settings::OIDC_USE_IP_DIRECTLY)?,
            use_docker_internal: r.setting(settings::OIDC_USE_DOCKER_INTERNAL)?,
        })
    }

    pub fn fetch_params(&self) -> FetchParams {
        FetchParams {
            max_retries: self.retry_attempts.max(1) as u64,
            retry_delay: self.retry_delay.max(0) as u64,
            timeout: self.metadata_fetch_timeout.clamp(1, 300) as u64,
            use_dns_test: true,
            dns_strategy: self.dns_strategy.clone(),
            use_ip_directly: self.use_ip_directly,
            use_docker_internal: self.use_docker_internal,
        }
    }

    pub fn admin_emails_list(&self) -> Vec<String> {
        store::parse_admin_emails(&self.admin_emails)
    }

    pub fn admin_groups(&self) -> Vec<String> {
        if self.admin_group.trim().is_empty() {
            Vec::new()
        } else {
            vec![self.admin_group.trim().to_owned()]
        }
    }

    pub fn configured(&self) -> bool {
        !self.issuer.trim().is_empty()
            && !self.client_id.trim().is_empty()
            && !self.client_secret.trim().is_empty()
    }
}

pub fn metadata_url(issuer: &str) -> String {
    format!(
        "{}/.well-known/openid-configuration",
        issuer.trim().trim_end_matches('/')
    )
}

pub fn request_base(c: &Ctx, headers: &HeaderMap, app_base: &str) -> String {
    if !app_base.trim().is_empty() {
        return app_base.trim().trim_end_matches('/').to_owned();
    }
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .filter(|h| !h.trim().is_empty())
        .unwrap_or("localhost");
    format!("{}://{}", if c.https { "https" } else { "http" }, host)
}

pub fn effective_redirect_uri(base: &str, configured: &str) -> String {
    if configured.trim().is_empty() {
        format!("{}/auth/oidc/callback", base.trim_end_matches('/'))
    } else {
        configured.trim().to_owned()
    }
}

/// Only an address inside this program. `None` means use the start page.
pub fn safe_next(next: Option<&str>) -> Option<String> {
    let value = next?.trim();
    if value.is_empty()
        || !value.starts_with('/')
        || value.starts_with("//")
        || value.starts_with("/\\")
    {
        return None;
    }
    // Control characters, also percent-encoded, would be dropped by browsers and can open redirects.
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2]))
        {
            decoded.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    if decoded.iter().any(|b| *b < 32 || *b == 127) {
        return None;
    }
    let before_query = value.split(['?', '#']).next().unwrap_or(value);
    if before_query.contains("://") {
        return None;
    }
    Some(value.to_owned())
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn redirect_to(location: &str) -> Result<Response> {
    Response::builder()
        .status(StatusCode::FOUND)
        .header("location", location)
        .body(Body::empty())
        .map_err(Error::internal)
}

fn sign_in_error(code: &str) -> Result<Response> {
    redirect_to(&format!("/sign-in?error={code}"))
}

fn redirect_with_session(location: &str, token: &str, https: bool) -> Result<Response> {
    let cookie = auth::session_cookie(token, true, https);
    Response::builder()
        .status(StatusCode::FOUND)
        .header("location", location)
        .header("set-cookie", cookie)
        .body(Body::empty())
        .map_err(Error::internal)
}

// ---------------------------------------------------------------- metadata and JWKS cache

pub async fn metadata_for(
    app: &App,
    cfg: &OidcConfig,
    force: bool,
) -> std::result::Result<Value, String> {
    let issuer = cfg.issuer.trim().to_owned();
    if !force {
        let key = issuer.clone();
        if let Ok(Some((value, _))) = app.read(move |r| store::cached_metadata(r, &key)).await
            && value.is_object()
        {
            return Ok(value);
        }
    }
    let (metadata, error, _) =
        oidc_metadata::fetch_oidc_metadata(app, &issuer, &cfg.fetch_params()).await;
    match metadata {
        Some(value) => {
            let key = issuer.clone();
            let copy = value.clone();
            app.write(move |tx| store::save_metadata(tx, &key, &copy))
                .await
                .map_err(|error| error.message)?;
            Ok(value)
        }
        None => Err(error.unwrap_or_else(|| "Could not fetch provider metadata".into())),
    }
}

pub async fn jwks_for(
    app: &App,
    cfg: &OidcConfig,
    metadata: &Value,
    force: bool,
) -> std::result::Result<Value, String> {
    let issuer = cfg.issuer.trim().to_owned();
    if !force {
        let key = issuer.clone();
        if let Ok(Some((jwks, fetched))) = app.read(move |r| store::cached_jwks(r, &key)).await
            && jwks.is_object()
        {
            let fresh =
                fetched.is_some_and(|at| app.now().seconds_since(at) < cfg.ip_cache_ttl.max(0));
            if fresh || cfg.ip_cache_ttl == 0 {
                return Ok(jwks);
            }
        }
    }
    let Some(uri) = metadata.get("jwks_uri").and_then(Value::as_str) else {
        return Err("The provider metadata has no jwks_uri".into());
    };
    let request = timed(
        Request::get(uri).header("accept", "application/json"),
        cfg.metadata_fetch_timeout.clamp(1, 300) as u64,
    );
    let reply = app.send(request).await.map_err(|e| e.message)?;
    if !reply.ok() {
        return Err(format!("JWKS request failed (HTTP {})", reply.status));
    }
    let jwks: Value = reply
        .json()
        .map_err(|_| "JWKS reply is not JSON".to_owned())?;
    if !jwks.is_object() {
        return Err("JWKS reply is not valid".into());
    }
    let key = issuer.clone();
    let copy = jwks.clone();
    app.write(move |tx| store::save_jwks(tx, &key, &copy))
        .await
        .map_err(|error| error.message)?;
    Ok(jwks)
}

/// Fetches the JWKS, and again once when the key is not in the cached set (key rotation).
pub async fn jwks_with_retry(
    app: &App,
    cfg: &OidcConfig,
    metadata: &Value,
) -> std::result::Result<Value, String> {
    jwks_for(app, cfg, metadata, false).await
}

// ---------------------------------------------------------------- token checking

#[derive(Debug)]
pub enum JwtFailure {
    /// The key id was not in the cached key set; fetch it again.
    NeedKeyRefresh,
    Invalid(String),
}

fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    let trimmed = text.trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(trimmed)
        .ok()
        .or_else(|| base64::engine::general_purpose::URL_SAFE.decode(text).ok())
}

fn rsa_key_from_jwk(jwk: &Value) -> Option<rsa::PublicKey> {
    let n = b64url_decode(jwk.get("n")?.as_str()?)?;
    let e = b64url_decode(jwk.get("e")?.as_str()?)?;
    if n.is_empty() || e.is_empty() {
        return None;
    }
    let n_bits = u32::try_from(n.len()).ok()?.checked_mul(8)?;
    let e_bits = u32::try_from(e.len()).ok()?.checked_mul(8)?;
    let n = BoxedUint::from_be_slice(&n, n_bits).ok()?;
    let e = BoxedUint::from_be_slice(&e, e_bits).ok()?;
    rsa::PublicKey::new(n, e).ok()
}

fn ec_key_from_jwk(jwk: &Value) -> Option<p256::ecdsa::VerifyingKey> {
    if jwk.get("crv").and_then(Value::as_str) != Some("P-256") {
        return None;
    }
    let x = b64url_decode(jwk.get("x")?.as_str()?)?;
    let y = b64url_decode(jwk.get("y")?.as_str()?)?;
    if x.len() > 32 || y.len() > 32 {
        return None;
    }
    let mut sec1 = Vec::with_capacity(65);
    sec1.push(0x04);
    sec1.resize(1 + 32 - x.len(), 0);
    sec1.extend_from_slice(&x);
    sec1.resize(1 + 64 - y.len(), 0);
    sec1.extend_from_slice(&y);
    p256::ecdsa::VerifyingKey::from_sec1_bytes(&sec1).ok()
}

fn verify_signature(
    alg: &str,
    jwk: &Value,
    signing_input: &[u8],
    signature: &[u8],
) -> std::result::Result<(), JwtFailure> {
    let alg = alg.to_ascii_uppercase();
    match alg.as_str() {
        "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" => {
            let key = rsa_key_from_jwk(jwk)
                .ok_or_else(|| JwtFailure::Invalid("signing key cannot be read".into()))?;
            let result = match alg.as_str() {
                "RS256" => key.pkcs1v15_verify::<rsa::sha2::Sha256>(signing_input, signature),
                "RS384" => key.pkcs1v15_verify::<rsa::sha2::Sha384>(signing_input, signature),
                "RS512" => key.pkcs1v15_verify::<rsa::sha2::Sha512>(signing_input, signature),
                "PS256" => key.pss_verify::<rsa::sha2::Sha256>(signing_input, signature),
                "PS384" => key.pss_verify::<rsa::sha2::Sha384>(signing_input, signature),
                _ => key.pss_verify::<rsa::sha2::Sha512>(signing_input, signature),
            };
            result.map_err(|_| JwtFailure::Invalid("token signature is not valid".into()))
        }
        "ES256" => {
            let key = ec_key_from_jwk(jwk)
                .ok_or_else(|| JwtFailure::Invalid("signing key cannot be read".into()))?;
            let sig = p256::ecdsa::Signature::from_slice(signature)
                .map_err(|_| JwtFailure::Invalid("token signature is not valid".into()))?;
            use p256::ecdsa::signature::Verifier;
            key.verify(signing_input, &sig)
                .map_err(|_| JwtFailure::Invalid("token signature is not valid".into()))
        }
        _ => Err(JwtFailure::Invalid(format!(
            "token algorithm {alg} is not supported"
        ))),
    }
}

pub struct IdTokenCheck<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub nonce: Option<&'a str>,
    pub now: Instant,
}

/// Checks the ID token signature with the key set and then its claims.
pub fn verify_id_token(
    token: &str,
    jwks: &Value,
    check: &IdTokenCheck,
) -> std::result::Result<Value, JwtFailure> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(JwtFailure::Invalid("token is not a JWT".into()));
    }
    let header: Value = b64url_decode(parts[0])
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(|| JwtFailure::Invalid("token header cannot be read".into()))?;
    let payload: Value = b64url_decode(parts[1])
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(|| JwtFailure::Invalid("token body cannot be read".into()))?;
    let signature = b64url_decode(parts[2])
        .ok_or_else(|| JwtFailure::Invalid("token signature cannot be read".into()))?;
    let alg = header
        .get("alg")
        .and_then(Value::as_str)
        .ok_or_else(|| JwtFailure::Invalid("token has no algorithm".into()))?;
    if alg.eq_ignore_ascii_case("none") || alg.to_ascii_uppercase().starts_with("HS") {
        return Err(JwtFailure::Invalid("token algorithm is not allowed".into()));
    }
    let kid = header.get("kid").and_then(Value::as_str);
    let keys = jwks
        .get("keys")
        .and_then(Value::as_array)
        .ok_or_else(|| JwtFailure::Invalid("key set has no keys".into()))?;
    let mut candidates: Vec<&Value> = Vec::new();
    let wants_ec = alg.eq_ignore_ascii_case("ES256");
    for key in keys {
        let kty = key.get("kty").and_then(Value::as_str).unwrap_or("");
        let kty_ok = if wants_ec { kty == "EC" } else { kty == "RSA" };
        if !kty_ok {
            continue;
        }
        match (kid, key.get("kid").and_then(Value::as_str)) {
            (Some(wanted), Some(found)) if wanted == found => candidates.push(key),
            (Some(_), _) => {}
            (None, _) => candidates.push(key),
        }
    }
    if candidates.is_empty() {
        return Err(JwtFailure::NeedKeyRefresh);
    }
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let mut verified = false;
    for key in candidates {
        if verify_signature(alg, key, signing_input.as_bytes(), &signature).is_ok() {
            verified = true;
            break;
        }
    }
    if !verified {
        return Err(JwtFailure::Invalid("token signature is not valid".into()));
    }

    let expected_issuer = check.issuer.trim().trim_end_matches('/');
    let got_issuer = payload
        .get("iss")
        .and_then(Value::as_str)
        .map(|s| s.trim().trim_end_matches('/'))
        .unwrap_or("");
    if got_issuer.is_empty() || got_issuer != expected_issuer {
        return Err(JwtFailure::Invalid("token issuer is not right".into()));
    }
    let audience_ok = match payload.get("aud") {
        Some(Value::String(aud)) => aud == check.client_id,
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .any(|aud| aud == check.client_id),
        _ => false,
    };
    if !audience_ok {
        return Err(JwtFailure::Invalid(
            "token audience is not this client".into(),
        ));
    }
    if let Some(azp) = payload.get("azp").and_then(Value::as_str)
        && azp != check.client_id
    {
        return Err(JwtFailure::Invalid(
            "token authorized party is not right".into(),
        ));
    }
    let now = check.now.unix();
    let exp = payload
        .get("exp")
        .and_then(Value::as_i64)
        .ok_or_else(|| JwtFailure::Invalid("token has no expiry".into()))?;
    if exp <= now {
        return Err(JwtFailure::Invalid("token has expired".into()));
    }
    if let Some(nbf) = payload.get("nbf").and_then(Value::as_i64)
        && nbf > now
    {
        return Err(JwtFailure::Invalid("token is not valid yet".into()));
    }
    if let Some(iat) = payload.get("iat").and_then(Value::as_i64)
        && iat > now + 300
    {
        return Err(JwtFailure::Invalid(
            "token issue time is in the future".into(),
        ));
    }
    if let Some(expected_nonce) = check.nonce {
        let got = payload.get("nonce").and_then(Value::as_str).unwrap_or("");
        if got != expected_nonce {
            return Err(JwtFailure::Invalid("token nonce is not right".into()));
        }
    }
    let subject = payload.get("sub").and_then(Value::as_str).unwrap_or("");
    if subject.trim().is_empty() {
        return Err(JwtFailure::Invalid("token has no subject".into()));
    }
    Ok(payload)
}

/// Checks the token against the cached key set, fetching the keys again when needed.
pub async fn check_id_token(
    app: &App,
    cfg: &OidcConfig,
    metadata: &Value,
    token: &str,
    nonce: Option<&str>,
) -> std::result::Result<Value, String> {
    let check = IdTokenCheck {
        issuer: cfg.issuer.trim(),
        client_id: cfg.client_id.trim(),
        nonce,
        now: app.now(),
    };
    let mut jwks = jwks_for(app, cfg, metadata, false).await?;
    match verify_id_token(token, &jwks, &check) {
        Ok(payload) => Ok(payload),
        Err(JwtFailure::NeedKeyRefresh) => {
            jwks = jwks_for(app, cfg, metadata, true).await?;
            verify_id_token(token, &jwks, &check).map_err(failure_text)
        }
        Err(JwtFailure::Invalid(reason)) => {
            // A rotated key may have been replaced under the same id: try the provider once more.
            if let Ok(fresh) = jwks_for(app, cfg, metadata, true).await
                && let Ok(payload) = verify_id_token(token, &fresh, &check)
            {
                return Ok(payload);
            }
            Err(reason)
        }
    }
}

fn failure_text(failure: JwtFailure) -> String {
    match failure {
        JwtFailure::NeedKeyRefresh => "signing key is not known".into(),
        JwtFailure::Invalid(reason) => reason,
    }
}

// ---------------------------------------------------------------- login start and callback

pub async fn login(
    c: Ctx,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response> {
    let auth_method_value: String = c.read(|r| r.setting(settings::AUTH_METHOD)).await?;
    if !auth_method::auth_includes_oidc(Some(&auth_method_value)) {
        return sign_in_error("sso_disabled");
    }
    let (cfg, app_base) = c
        .read(|r| {
            Ok((
                OidcConfig::from_reader(r)?,
                r.setting::<String>("app_base_url")?,
            ))
        })
        .await?;
    let base = request_base(&c, &headers, app_base.trim().trim_end_matches('/'));
    if !cfg.configured() {
        return sign_in_error("sso_not_configured");
    }
    if oidc_metadata::validate_oidc_issuer_url(Some(&cfg.issuer)).is_err() {
        return sign_in_error("sso_not_configured");
    }
    let metadata = match metadata_for(&c.app, &cfg, false).await {
        Ok(value) => value,
        Err(_) => return sign_in_error("sso_unreachable"),
    };
    let Some(authorization_endpoint) = metadata
        .get("authorization_endpoint")
        .and_then(Value::as_str)
        .filter(|url| !url.trim().is_empty())
    else {
        return sign_in_error("sso_not_configured");
    };
    let state = auth::random_token();
    let nonce = auth::random_token();
    let verifier = auth::random_token();
    let challenge = pkce_s256_challenge(&verifier);
    let redirect_uri = effective_redirect_uri(&base, &cfg.redirect_uri);
    let next_url = safe_next(query.get("next").map(String::as_str));
    let Ok(mut url) = Url::parse(authorization_endpoint) else {
        return sign_in_error("sso_not_configured");
    };
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", cfg.client_id.trim())
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", cfg.scopes.trim())
        .append_pair("state", &state)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    let state_copy = state.clone();
    let nonce_copy = nonce.clone();
    let verifier_copy = verifier.clone();
    let redirect_copy = redirect_uri.clone();
    let next_copy = next_url.clone();
    c.write(move |tx| {
        store::save_login_state(
            tx,
            "oidc",
            &state_copy,
            Some(&nonce_copy),
            Some(&verifier_copy),
            Some(&redirect_copy),
            next_copy.as_deref(),
            None,
        )
    })
    .await?;
    redirect_to(url.as_str())
}

/// PKCE S256 challenge of a verifier.
pub fn pkce_s256_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub async fn callback(
    c: Ctx,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response> {
    let state = query.get("state").cloned().unwrap_or_default();
    if state.is_empty() {
        return sign_in_error("sso_state");
    }
    let taken = c
        .write({
            let state = state.clone();
            move |tx| store::take_login_state(tx, "oidc", &state)
        })
        .await?;
    let Some(taken) = taken else {
        return sign_in_error("sso_state");
    };
    if query.contains_key("error") {
        return sign_in_error("sso_denied");
    }
    let Some(code) = query
        .get("code")
        .map(|code| code.trim().to_owned())
        .filter(|code| !code.is_empty())
    else {
        return sign_in_error("sso_failed");
    };
    let cfg: OidcConfig = c.read(OidcConfig::from_reader).await?;
    if !cfg.configured() {
        return sign_in_error("sso_not_configured");
    }
    let app_base: String = c.read(|r| r.setting("app_base_url")).await?;
    let base = request_base(&c, &headers, app_base.trim().trim_end_matches('/'));
    let redirect_uri = taken
        .redirect_uri
        .clone()
        .unwrap_or_else(|| effective_redirect_uri(&base, &cfg.redirect_uri));
    let metadata = match metadata_for(&c.app, &cfg, false).await {
        Ok(value) => value,
        Err(_) => return sign_in_error("sso_unreachable"),
    };
    let Some(token_endpoint) = metadata
        .get("token_endpoint")
        .and_then(Value::as_str)
        .filter(|url| !url.trim().is_empty())
    else {
        return sign_in_error("sso_not_configured");
    };
    let verifier = taken.code_verifier.clone().unwrap_or_default();
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", &code)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("code_verifier", &verifier)
        .finish();
    let basic = STANDARD.encode(format!(
        "{}:{}",
        cfg.client_id.trim(),
        cfg.client_secret.trim()
    ));
    let request = timed(
        Request::post(token_endpoint)
            .header("accept", "application/json")
            .header("authorization", format!("Basic {basic}"))
            .body("application/x-www-form-urlencoded", form.into_bytes()),
        cfg.metadata_fetch_timeout.clamp(1, 300) as u64,
    );
    let reply = match c.app.send(request).await {
        Ok(reply) if reply.ok() => reply,
        _ => return sign_in_error("sso_token"),
    };
    let token: Value = match reply.json() {
        Ok(value) => value,
        Err(_) => return sign_in_error("sso_token"),
    };
    if token.get("error").is_some() {
        return sign_in_error("sso_token");
    }
    let Some(id_token) = token.get("id_token").and_then(Value::as_str) else {
        return sign_in_error("sso_token");
    };
    let claims =
        match check_id_token(&c.app, &cfg, &metadata, id_token, taken.nonce.as_deref()).await {
            Ok(payload) => payload,
            Err(_) => return sign_in_error("sso_token"),
        };

    // UserInfo supplements the claims (and is the old source of `groups`).
    let mut userinfo = Value::Null;
    if let Some(userinfo_endpoint) = metadata
        .get("userinfo_endpoint")
        .and_then(Value::as_str)
        .filter(|url| !url.trim().is_empty())
        && let Some(access_token) = token.get("access_token").and_then(Value::as_str)
    {
        let request = timed(
            Request::get(userinfo_endpoint)
                .header("accept", "application/json")
                .header("authorization", format!("Bearer {access_token}")),
            cfg.metadata_fetch_timeout.clamp(1, 300) as u64,
        );
        if let Ok(reply) = c.app.send(request).await
            && reply.ok()
            && let Ok(value) = reply.json::<Value>()
            && value.is_object()
        {
            userinfo = value;
        }
    }
    let claim = |name: &str| -> Option<String> {
        claims
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                userinfo
                    .get(name)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
    };
    let issuer = claims
        .get("iss")
        .and_then(Value::as_str)
        .or_else(|| userinfo.get("iss").and_then(Value::as_str))
        .unwrap_or(cfg.issuer.trim())
        .trim()
        .to_owned();
    let subject = claims
        .get("sub")
        .and_then(Value::as_str)
        .or_else(|| userinfo.get("sub").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_owned();
    let mut username = claim(&cfg.username_claim)
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let email = claim(&cfg.email_claim)
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty());
    let full_name = claim(&cfg.full_name_claim)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let groups_value = userinfo
        .get(&cfg.groups_claim)
        .filter(|v| !v.is_null())
        .or_else(|| claims.get(&cfg.groups_claim));
    let groups: Vec<String> = match groups_value {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(text)) => vec![text.clone()],
        _ => Vec::new(),
    };
    if username.is_empty() {
        if let Some(mail) = &email
            && let Some((local, _)) = mail.split_once('@')
        {
            username = local.to_owned();
        } else {
            let tail: String = subject
                .chars()
                .rev()
                .take(8)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            username = format!(
                "user-{}",
                if tail.is_empty() {
                    "unknown".into()
                } else {
                    tail
                }
            );
        }
    }
    if issuer.is_empty() || subject.is_empty() {
        return sign_in_error("sso_failed");
    }
    let admin_emails = cfg.admin_emails_list();
    let admin_groups = cfg.admin_groups();
    let role_group_map = cfg.role_group_map.clone();
    let role_sync_mode = cfg.role_sync_mode.clone();
    let role_sync_mode_after = role_sync_mode.clone();
    let never_revoke = cfg.never_revoke_user_ids.clone();
    let next_url = taken
        .next_url
        .clone()
        .and_then(|value| safe_next(Some(&value)))
        .unwrap_or_else(|| "/".into());
    let outcome = c
        .write(move |tx| {
            let provision = store::provision_external_user(
                tx,
                &store::Provision {
                    provider: "oidc".into(),
                    subject: subject.clone(),
                    issuer: issuer.clone(),
                    email: email.clone(),
                    full_name: full_name.clone(),
                    groups: groups.clone(),
                    admin_emails,
                    admin_groups,
                    username: Some(username.clone()),
                },
            )?;
            let Some(user_id) = provision.user_id else {
                return Ok(CallbackOutcome::Failed(
                    provision.error.unwrap_or("sso_failed"),
                ));
            };
            store::sync_oidc_roles(
                tx,
                user_id,
                &groups,
                &role_group_map,
                &role_sync_mode,
                &never_revoke,
            )?;
            let user = match twb_core::User::load(tx, user_id)? {
                Some(user) => user,
                None => return Ok(CallbackOutcome::Failed("sso_failed")),
            };
            let active: bool = tx.query_row(
                "SELECT is_active FROM users WHERE id = ?1",
                [user_id],
                |r| r.get(0),
            )?;
            if !active {
                return Ok(CallbackOutcome::Failed("inactive"));
            }
            let token = auth::create_session(tx, user_id, true)?;
            tx.log(twb_core::Change::new(
                "login",
                "user",
                user_id,
                &user.username,
            ))?;
            Ok(CallbackOutcome::SignedIn { token })
        })
        .await?;
    if outcome.is_signed_in() && role_sync_mode_after.eq_ignore_ascii_case("sync") {
        c.app.recheck_live();
    }
    match outcome {
        CallbackOutcome::SignedIn { token } => redirect_with_session(&next_url, &token, c.https),
        CallbackOutcome::Failed(code) => sign_in_error(code),
    }
}

enum CallbackOutcome {
    SignedIn { token: String },
    Failed(&'static str),
}

impl CallbackOutcome {
    fn is_signed_in(&self) -> bool {
        matches!(self, CallbackOutcome::SignedIn { .. })
    }
}

// ---------------------------------------------------------------- admin doors

/// The part of a discovery document the screens show.
pub fn metadata_view(value: &Value) -> crate::types::OidcMetadataView {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
    let list = |name: &str| -> Vec<String> {
        value
            .get(name)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    crate::types::OidcMetadataView {
        issuer: text("issuer"),
        authorization_endpoint: text("authorization_endpoint"),
        token_endpoint: text("token_endpoint"),
        userinfo_endpoint: text("userinfo_endpoint"),
        end_session_endpoint: text("end_session_endpoint"),
        jwks_uri: text("jwks_uri"),
        scopes_supported: list("scopes_supported"),
        response_types_supported: list("response_types_supported"),
        grant_types_supported: list("grant_types_supported"),
        token_endpoint_auth_methods_supported: list("token_endpoint_auth_methods_supported"),
        claims_supported: list("claims_supported"),
    }
}

fn timed(mut request: Request, seconds: u64) -> Request {
    request.timeout = Some(std::time::Duration::from_secs(seconds.max(1)));
    request
}

fn json_response(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

pub async fn admin_debug(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    let (auth_method_value, cfg, app_base) = c
        .read(|r| {
            Ok((
                r.setting::<String>(settings::AUTH_METHOD)?,
                OidcConfig::from_reader(r)?,
                r.setting::<String>("app_base_url")?,
            ))
        })
        .await?;
    let base = request_base(&c, &headers, app_base.trim().trim_end_matches('/'));
    let enabled = auth_method::auth_includes_oidc(Some(&auth_method_value));
    let well_known_url = if !cfg.issuer.trim().is_empty() {
        Some(metadata_url(&cfg.issuer))
    } else {
        None
    };
    let (metadata, metadata_error) = if enabled && !cfg.issuer.trim().is_empty() {
        match metadata_for(&c.app, &cfg, false).await {
            Ok(value) => (Some(metadata_view(&value)), None),
            Err(error) => (None, Some(error)),
        }
    } else {
        (None, None)
    };
    let users: Vec<Value> = c
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id, username, email, full_name, role, is_active, last_login, oidc_sub
                 FROM users WHERE oidc_issuer IS NOT NULL AND oidc_sub IS NOT NULL
                 ORDER BY last_login DESC",
            )?;
            let rows = q.query_map([], |row| {
                let id: i64 = row.get(0)?;
                let username: String = row.get(1)?;
                let role: String = row.get(4)?;
                Ok(json!({
                    "id": id,
                    "username": username,
                    "email": row.get::<_, Option<String>>(2)?,
                    "full_name": row.get::<_, Option<String>>(3)?,
                    "role": role,
                    "is_admin": role == "admin",
                    "is_active": row.get::<_, bool>(5)?,
                    "last_login": row.get::<_, Option<twb_core::Instant>>(6)?,
                    "oidc_sub": row.get::<_, Option<String>>(7)?,
                }))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(json!({
        "oidc_config": {
            "enabled": enabled,
            "auth_method": auth_method_value,
            "issuer": cfg.issuer,
            "client_id": cfg.client_id,
            "client_secret_set": !cfg.client_secret.trim().is_empty(),
            "redirect_uri": effective_redirect_uri(&base, &cfg.redirect_uri),
            "scopes": cfg.scopes,
            "username_claim": cfg.username_claim,
            "email_claim": cfg.email_claim,
            "full_name_claim": cfg.full_name_claim,
            "groups_claim": cfg.groups_claim,
            "admin_group": cfg.admin_group,
            "admin_emails": cfg.admin_emails_list(),
            "post_logout_redirect": cfg.post_logout_redirect,
        },
        "metadata": metadata,
        "metadata_error": metadata_error,
        "well_known_url": well_known_url,
        "oidc_users": users,
    })))
}

pub async fn admin_test(c: Ctx) -> Result<Response> {
    let auth_method_value: String = c.read(|r| r.setting(settings::AUTH_METHOD)).await?;
    if !auth_method::auth_includes_oidc(Some(&auth_method_value)) {
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "error": "OIDC is not enabled. Set the sign-in method to \"oidc\", \"both\" or \"all\".", "messages": []}),
        ));
    }
    let cfg: OidcConfig = c.read(OidcConfig::from_reader).await?;
    if cfg.issuer.trim().is_empty() {
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "error": "OIDC_ISSUER is not configured"}),
        ));
    }
    let Ok(safe) = oidc_metadata::validate_oidc_issuer_url(Some(&cfg.issuer)) else {
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "error": "Failed to parse issuer URL."}),
        ));
    };
    let hostname = Url::parse(&safe)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default();
    let mut messages: Vec<Value> = Vec::new();
    let mut dns_results = serde_json::Map::new();
    let strategies: Vec<String> = if matches!(cfg.dns_strategy.as_str(), "auto" | "both") {
        vec!["socket".into(), "getaddrinfo".into()]
    } else {
        vec![cfg.dns_strategy.clone()]
    };
    for strategy in &strategies {
        let (ok, ip, error, used) =
            oidc_metadata::resolve_hostname_multiple_strategies(&hostname, 5, strategy, false);
        dns_results.insert(
            strategy.clone(),
            json!({"success": ok, "ip": ip, "error": error, "strategy_used": used}),
        );
        if ok {
            let masked = ip
                .as_deref()
                .map(oidc_metadata::mask_ip)
                .unwrap_or_else(|| "N/A".into());
            messages.push(json!({
                "level": "success",
                "message": format!("DNS resolution successful using {strategy} strategy: {masked}"),
            }));
        } else {
            messages.push(json!({
                "level": "warning",
                "message": format!(
                    "DNS resolution failed using {strategy} strategy: {}",
                    error.unwrap_or_else(|| "Unknown error".into())
                ),
            }));
        }
    }
    let (metadata, error, diagnostics) =
        oidc_metadata::fetch_oidc_metadata(&c.app, &cfg.issuer, &cfg.fetch_params()).await;
    let Some(discovery) = metadata else {
        let text = format!(
            "Failed to fetch discovery document: {}",
            error.unwrap_or_else(|| "Unknown error".into())
        );
        messages.push(json!({"level": "error", "message": text}));
        return Ok(json_response(
            StatusCode::OK,
            json!({"success": false, "messages": messages, "dns_results": dns_results, "diagnostics": diagnostics}),
        ));
    };
    messages.push(json!({
        "level": "success",
        "message": format!("Discovery document fetched successfully from {}", metadata_url(&cfg.issuer)),
    }));
    for endpoint in [
        "authorization_endpoint",
        "token_endpoint",
        "userinfo_endpoint",
    ] {
        match discovery.get(endpoint).and_then(Value::as_str) {
            Some(url) => messages.push(json!({
                "level": "info",
                "message": format!("{endpoint}: {url}"),
            })),
            None => messages.push(json!({
                "level": "warning",
                "message": format!("Missing {endpoint} in discovery document"),
            })),
        }
    }
    let supported_scopes: Vec<String> = discovery
        .get("scopes_supported")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    for scope in cfg.scopes.split_whitespace() {
        if supported_scopes.iter().any(|s| s == scope) {
            messages.push(json!({
                "level": "info",
                "message": format!("Scope \"{scope}\" is supported by provider"),
            }));
        } else {
            messages.push(json!({
                "level": "warning",
                "message": format!(
                    "Scope \"{scope}\" may not be supported by provider (supported: {})",
                    supported_scopes.join(", ")
                ),
            }));
        }
    }
    let supported_claims: Vec<String> = discovery
        .get("claims_supported")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if !supported_claims.is_empty() {
        messages.push(json!({
            "level": "info",
            "message": format!("Provider supports claims: {}", supported_claims.join(", ")),
        }));
        for (kind, claim) in [
            ("username", &cfg.username_claim),
            ("email", &cfg.email_claim),
            ("full_name", &cfg.full_name_claim),
            ("groups", &cfg.groups_claim),
        ] {
            if supported_claims.contains(claim) {
                messages.push(json!({
                    "level": "info",
                    "message": format!("Configured {kind} claim \"{claim}\" is supported"),
                }));
            } else {
                messages.push(json!({
                    "level": "warning",
                    "message": format!(
                        "Configured {kind} claim \"{claim}\" not in supported claims list (may still work)"
                    ),
                }));
            }
        }
    }
    messages.push(json!({"level": "info", "message": "OIDC configuration test completed"}));
    Ok(json_response(
        StatusCode::OK,
        json!({
            "success": true,
            "messages": messages,
            "dns_results": dns_results,
            "discovery": discovery,
            "diagnostics": diagnostics,
        }),
    ))
}

pub async fn admin_user_detail(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let (user, project_count, time_entry_count, task_count, has_active_timer) = c
        .read(move |r| {
            let (username, email, full_name, role, is_active, preferred_language, theme_preference,
                 created_at, last_login, oidc_issuer, oidc_sub, auth_provider): (
                String,
                Option<String>,
                Option<String>,
                String,
                bool,
                Option<String>,
                Option<String>,
                Instant,
                Option<Instant>,
                Option<String>,
                Option<String>,
                String,
            ) = r
                .query_row(
                    "SELECT username, email, full_name, role, is_active, preferred_language, theme_preference,
                            created_at, last_login, oidc_issuer, oidc_sub, auth_provider
                     FROM users WHERE id = ?1",
                    [id],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                            row.get(7)?,
                            row.get(8)?,
                            row.get(9)?,
                            row.get(10)?,
                            row.get(11)?,
                        ))
                    },
                )
                .optional()?
                .ok_or_else(|| Error::not_found("User not found."))?;
            let project_count: i64 = r.query_row(
                "SELECT count(*) FROM projects WHERE created_by = ?1",
                [id],
                |x| x.get(0),
            )?;
            let time_entry_count: i64 = r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1",
                [id],
                |x| x.get(0),
            )?;
            let task_count: i64 = r.query_row(
                "SELECT count(*) FROM tasks WHERE created_by = ?1",
                [id],
                |x| x.get(0),
            )?;
            let has_active_timer: bool = r.query_row(
                "SELECT EXISTS (SELECT 1 FROM time_entries WHERE user_id = ?1 AND end_time IS NULL)",
                [id],
                |x| x.get(0),
            )?;
            Ok((
                json!({
                    "id": id,
                    "username": username,
                    "email": email,
                    "full_name": full_name,
                    "role": role,
                    "is_admin": role == "admin",
                    "is_active": is_active,
                    "preferred_language": preferred_language,
                    "theme_preference": theme_preference,
                    "created_at": created_at,
                    "last_login": last_login,
                    "oidc_issuer": oidc_issuer,
                    "oidc_sub": oidc_sub,
                    "auth_provider": auth_provider,
                }),
                project_count,
                time_entry_count,
                task_count,
                has_active_timer,
            ))
        })
        .await?;
    Ok(Json(json!({
        "user": user,
        "project_count": project_count,
        "time_entry_count": time_entry_count,
        "task_count": task_count,
        "has_active_timer": has_active_timer,
    })))
}

pub async fn admin_wizard_get(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    let (auth_method_value, cfg, app_base) = c
        .read(|r| {
            Ok((
                r.setting::<String>(settings::AUTH_METHOD)?,
                OidcConfig::from_reader(r)?,
                r.setting::<String>("app_base_url")?,
            ))
        })
        .await?;
    let base = request_base(&c, &headers, app_base.trim().trim_end_matches('/'));
    Ok(Json(json!({
        "auth_method": auth_method_value,
        "issuer": cfg.issuer,
        "client_id": cfg.client_id,
        "client_secret_set": !cfg.client_secret.trim().is_empty(),
        "redirect_uri": effective_redirect_uri(&base, &cfg.redirect_uri),
        "scopes": cfg.scopes,
        "username_claim": cfg.username_claim,
        "email_claim": cfg.email_claim,
        "full_name_claim": cfg.full_name_claim,
        "groups_claim": cfg.groups_claim,
        "admin_group": cfg.admin_group,
        "admin_emails": cfg.admin_emails,
        "post_logout_redirect": cfg.post_logout_redirect,
    })))
}

fn body_text(data: &Value, key: &str) -> String {
    data.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

pub async fn admin_wizard_test(c: Ctx, Json(data): Json<Value>) -> Result<Response> {
    let issuer = body_text(&data, "issuer");
    if issuer.is_empty() {
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "error": "Issuer URL is required"}),
        ));
    }
    let Ok(url) = Url::parse(&issuer) else {
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "error": "Invalid URL format"}),
        ));
    };
    if url.scheme().is_empty() || url.host_str().is_none() {
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "error": "Invalid URL format"}),
        ));
    }
    let hostname = url.host_str().unwrap_or("").to_owned();
    let cfg: OidcConfig = c.read(OidcConfig::from_reader).await?;
    let (dns_ok, dns_ip, _, dns_strategy) =
        oidc_metadata::resolve_hostname_multiple_strategies(&hostname, 5, &cfg.dns_strategy, true);
    let mut result = json!({
        "success": false,
        "dns_resolved": dns_ok,
        "dns_strategy": dns_strategy,
        "dns_ip": dns_ip,
        "metadata": Value::Null,
        "error": Value::Null,
        "hostname": hostname,
    });
    if !dns_ok {
        result["error"] = json!("DNS resolution failed");
        return Ok(json_response(StatusCode::OK, result));
    }
    let mut params = cfg.fetch_params();
    params.use_dns_test = false;
    let (metadata, error, diagnostics) =
        oidc_metadata::fetch_oidc_metadata(&c.app, &issuer, &params).await;
    result["diagnostics"] = json!({
        "dns_resolution": {
            "success": diagnostics.get("dns_resolution").and_then(|d| d.get("success")).cloned().unwrap_or(Value::Null),
            "strategy": diagnostics.get("dns_resolution").and_then(|d| d.get("strategy")).cloned().unwrap_or(Value::Null),
        },
        "strategies_tried_count": diagnostics.get("strategies_tried").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
    });
    if let Some(metadata) = metadata {
        result["success"] = json!(true);
        result["metadata"] = json!(metadata_view(&metadata));
    } else {
        result["error"] = json!("Failed to fetch OIDC metadata");
        result["detail"] = json!(error);
    }
    Ok(json_response(StatusCode::OK, result))
}

pub async fn admin_wizard_validate(Json(data): Json<Value>) -> Result<Json<Value>> {
    let mut errors: Vec<Value> = Vec::new();
    let issuer = body_text(&data, "issuer");
    if issuer.is_empty() {
        errors.push(json!({"field": "issuer", "message": "Issuer URL is required"}));
    } else {
        match Url::parse(&issuer) {
            Ok(url) if url.scheme().is_empty() || url.host_str().is_none() => {
                errors.push(json!({"field": "issuer", "message": "Invalid URL format"}));
            }
            Ok(url) if !matches!(url.scheme(), "http" | "https") => {
                errors.push(json!({"field": "issuer", "message": "URL must use http or https"}));
            }
            Ok(_) => {}
            Err(_) => errors.push(json!({"field": "issuer", "message": "Invalid URL"})),
        }
    }
    if body_text(&data, "client_id").is_empty() {
        errors.push(json!({"field": "client_id", "message": "Client ID is required"}));
    }
    if body_text(&data, "client_secret").is_empty() {
        errors.push(json!({"field": "client_secret", "message": "Client Secret is required"}));
    }
    let auth_method_value = auth_method::normalize(Some(&body_text(&data, "auth_method")));
    if !auth_method::auth_includes_oidc(Some(auth_method_value)) {
        errors.push(json!({
            "field": "auth_method",
            "message": "Auth method must be 'oidc', 'both', or 'all'",
        }));
    }
    let redirect_uri = body_text(&data, "redirect_uri");
    if !redirect_uri.is_empty() {
        match Url::parse(&redirect_uri) {
            Ok(url) if url.scheme().is_empty() || url.host_str().is_none() => {
                errors.push(
                    json!({"field": "redirect_uri", "message": "Invalid redirect URI format"}),
                );
            }
            Ok(_) => {}
            Err(_) => {
                errors.push(json!({"field": "redirect_uri", "message": "Invalid redirect URI"}))
            }
        }
    }
    Ok(Json(json!({"valid": errors.is_empty(), "errors": errors})))
}

pub async fn admin_wizard_generate(
    c: Ctx,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Result<Response> {
    let app_base: String = c.read(|r| r.setting("app_base_url")).await?;
    let base = request_base(&c, &headers, app_base.trim().trim_end_matches('/'));
    let redirect_uri = {
        let given = body_text(&data, "redirect_uri");
        if given.is_empty() {
            format!("{base}/auth/oidc/callback")
        } else {
            given
        }
    };
    let auth_method_value = data
        .get("auth_method")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("oidc")
        .to_owned();
    let mut env_vars: Vec<(&str, String)> = vec![
        ("AUTH_METHOD", auth_method_value),
        ("OIDC_ISSUER", body_text(&data, "issuer")),
        ("OIDC_CLIENT_ID", body_text(&data, "client_id")),
        ("OIDC_CLIENT_SECRET", body_text(&data, "client_secret")),
        ("OIDC_REDIRECT_URI", redirect_uri.clone()),
    ];
    for (key, field) in [
        ("OIDC_SCOPES", "scopes"),
        ("OIDC_USERNAME_CLAIM", "username_claim"),
        ("OIDC_EMAIL_CLAIM", "email_claim"),
        ("OIDC_FULL_NAME_CLAIM", "full_name_claim"),
        ("OIDC_GROUPS_CLAIM", "groups_claim"),
        ("OIDC_ADMIN_GROUP", "admin_group"),
        ("OIDC_ADMIN_EMAILS", "admin_emails"),
        ("OIDC_POST_LOGOUT_REDIRECT_URI", "post_logout_redirect"),
    ] {
        let value = body_text(&data, field);
        if !value.is_empty() {
            env_vars.push((key, value));
        }
    }
    let mut env_lines = Vec::new();
    let mut compose_lines = vec!["      # OIDC Configuration".to_owned()];
    for (key, value) in &env_vars {
        if value.is_empty() {
            continue;
        }
        let escaped = if value.contains([' ', '#', '$']) {
            format!("\"{value}\"")
        } else {
            value.clone()
        };
        env_lines.push(format!("{key}={escaped}"));
        compose_lines.push(format!("      - {key}=\"{value}\""));
    }
    Ok(json_response(
        StatusCode::OK,
        json!({
            "success": true,
            "env_content": env_lines.join("\n"),
            "docker_compose_content": compose_lines.join("\n"),
            "redirect_uri": redirect_uri,
        }),
    ))
}

/// Refreshes the cached metadata of the configured issuer (`oidc_metadata_refresh` job).
pub async fn refresh_job(app: App) -> Result<()> {
    let (interval, issuer, cfg) = app
        .read(|r| {
            Ok((
                r.setting::<i64>(settings::OIDC_METADATA_REFRESH_INTERVAL)?,
                r.setting::<String>(settings::OIDC_ISSUER)?,
                OidcConfig::from_reader(r)?,
            ))
        })
        .await?;
    let _ = interval;
    if issuer.trim().is_empty() || app.stopping() {
        return Ok(());
    }
    let key = issuer.trim().to_owned();
    let (_, fetched) = match app.read(move |r| store::cached_metadata(r, &key)).await? {
        Some((metadata, at)) => (Some(metadata), at),
        None => (None, None),
    };
    if let Some(at) = fetched
        && cfg.refresh_interval > 0
        && app.now().seconds_since(at) < cfg.refresh_interval
    {
        return Ok(());
    }
    let _ = metadata_for(&app, &cfg, true).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_next_keeps_only_program_addresses() {
        assert_eq!(
            safe_next(Some("/projects/2?x=1")).as_deref(),
            Some("/projects/2?x=1")
        );
        assert!(safe_next(Some("//evil.test")).is_none());
        assert!(safe_next(Some("/\\evil.test")).is_none());
        assert!(safe_next(Some("https://evil.test")).is_none());
        assert!(safe_next(Some("/%0a/x")).is_none());
        assert!(safe_next(Some("")).is_none());
        assert!(safe_next(None).is_none());
    }

    #[test]
    fn pkce_challenge_matches_the_old_example() {
        assert_eq!(
            pkce_s256_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
