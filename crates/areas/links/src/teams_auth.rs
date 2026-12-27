//! Bot Framework token checks for incoming Microsoft Teams activities.
//! Docs read 2026-12-26: `https://learn.microsoft.com/en-us/azure/bot-service/rest-api/bot-framework-rest-connector-authentication`
//! The OpenID metadata and key documents are fetched through `core::http` (so tests use their stand-in).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant as WallInstant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rsa::BoxedUint;
use serde_json::Value;
use twb_core::App;
use twb_core::http;

const OPENID_URL: &str = "https://login.botframework.com/v1/.well-known/openidconfiguration";
const EXPECTED_ISSUER: &str = "https://api.botframework.com";
const KEY_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
const CLOCK_SKEW_SECONDS: i64 = 300;

#[derive(Debug, Clone)]
struct Jwk {
    kid: String,
    key: rsa::PublicKey,
}

#[derive(Debug, Clone)]
struct CachedKeys {
    fetched_at: WallInstant,
    keys: Vec<Jwk>,
}

fn cache() -> &'static Mutex<HashMap<String, CachedKeys>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedKeys>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_key(app: &App) -> String {
    app.data_dir().to_string_lossy().into_owned()
}

fn b64url(text: &str) -> Option<Vec<u8>> {
    let trimmed = text.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD.decode(trimmed).ok().or_else(|| {
        base64::engine::general_purpose::URL_SAFE
            .decode(text.trim())
            .ok()
    })
}

fn rsa_key_from_jwk(jwk: &Value) -> Option<rsa::PublicKey> {
    let n = b64url(jwk.get("n")?.as_str()?)?;
    let e = b64url(jwk.get("e")?.as_str()?)?;
    if n.is_empty() || e.is_empty() {
        return None;
    }
    let n_bits = u32::try_from(n.len()).ok()?.checked_mul(8)?;
    let e_bits = u32::try_from(e.len()).ok()?.checked_mul(8)?;
    let n = BoxedUint::from_be_slice(&n, n_bits).ok()?;
    let e = BoxedUint::from_be_slice(&e, e_bits).ok()?;
    rsa::PublicKey::new(n, e).ok()
}

async fn fetch(app: &App) -> std::result::Result<CachedKeys, String> {
    let reply = app
        .send(http::Request::get(OPENID_URL).header("accept", "application/json"))
        .await
        .map_err(|e| format!("openid configuration: {}", e.message))?;
    if reply.status != 200 {
        return Err(format!("openid configuration HTTP {}", reply.status));
    }
    let metadata: Value = reply
        .json()
        .map_err(|e| format!("openid configuration: {}", e.message))?;
    let issuer = metadata.get("issuer").and_then(Value::as_str).unwrap_or("");
    if issuer != EXPECTED_ISSUER {
        return Err("openid configuration issuer is not the Bot Framework issuer".to_owned());
    }
    let jwks_uri = metadata
        .get("jwks_uri")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("https://"))
        .ok_or_else(|| "openid configuration has no https jwks_uri".to_owned())?
        .to_owned();
    let algorithms = metadata
        .get("id_token_signing_alg_values_supported")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    if !algorithms.contains(&"RS256") {
        return Err("openid configuration does not list RS256".to_owned());
    }
    let reply = app
        .send(http::Request::get(&jwks_uri).header("accept", "application/json"))
        .await
        .map_err(|e| format!("signing keys: {}", e.message))?;
    if reply.status != 200 {
        return Err(format!("signing keys HTTP {}", reply.status));
    }
    let document: Value = reply
        .json()
        .map_err(|e| format!("signing keys: {}", e.message))?;
    let mut keys = Vec::new();
    for item in document
        .get("keys")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        if item.get("kty").and_then(Value::as_str) != Some("RSA") {
            continue;
        }
        if let Some(alg) = item.get("alg").and_then(Value::as_str)
            && alg != "RS256"
        {
            continue;
        }
        let Some(kid) = item
            .get("kid")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(key) = rsa_key_from_jwk(&item) else {
            continue;
        };
        keys.push(Jwk {
            kid: kid.to_owned(),
            key,
        });
    }
    if keys.is_empty() {
        return Err("signing keys document has no usable RS256 key".to_owned());
    }
    Ok(CachedKeys {
        fetched_at: WallInstant::now(),
        keys,
    })
}

async fn cached(app: &App, force: bool) -> std::result::Result<CachedKeys, String> {
    let key = cache_key(app);
    let now = WallInstant::now();
    if !force {
        let guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get(&key)
            && now.duration_since(entry.fetched_at) < KEY_LIFETIME
        {
            return Ok(entry.clone());
        }
    }
    let fresh = fetch(app).await?;
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(key, fresh.clone());
    Ok(fresh)
}

fn find_key<'a>(keys: &'a [Jwk], kid: &str) -> Option<&'a rsa::PublicKey> {
    keys.iter().find(|k| k.kid == kid).map(|k| &k.key)
}

fn check_claims(
    payload: &Value,
    audience: &str,
    activity: &Value,
    now: i64,
) -> std::result::Result<(), String> {
    if payload.get("iss").and_then(Value::as_str) != Some(EXPECTED_ISSUER) {
        return Err("issuer is not the Bot Framework issuer".to_owned());
    }
    let aud_ok = match payload.get("aud") {
        Some(Value::String(value)) => value == audience,
        Some(Value::Array(list)) => list.iter().any(|v| v.as_str() == Some(audience)),
        _ => false,
    };
    if !aud_ok {
        return Err("audience is not this bot's app id".to_owned());
    }
    let exp = payload
        .get("exp")
        .and_then(Value::as_i64)
        .ok_or_else(|| "token has no exp".to_owned())?;
    if now > exp.saturating_add(CLOCK_SKEW_SECONDS) {
        return Err("token is expired".to_owned());
    }
    if let Some(nbf) = payload.get("nbf").and_then(Value::as_i64)
        && nbf > now.saturating_add(CLOCK_SKEW_SECONDS)
    {
        return Err("token is not valid yet".to_owned());
    }
    let claim = payload
        .get("serviceUrl")
        .or_else(|| payload.get("serviceurl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "token has no serviceUrl claim".to_owned())?;
    let activity_url = activity
        .get("serviceUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "activity has no serviceUrl".to_owned())?;
    if claim != activity_url {
        return Err("serviceUrl claim does not match the activity".to_owned());
    }
    Ok(())
}

/// Checks a Bot Framework bearer token fully: RS256 signature with the published key set (cached and
/// renewed), issuer, audience, serviceUrl claim and validity time with a five-minute skew.
pub async fn verify(
    app: &App,
    auth_header: Option<&str>,
    activity: &Value,
    audience: &str,
) -> std::result::Result<(), String> {
    if audience.trim().is_empty() {
        return Err("the Microsoft Teams app id is not configured".to_owned());
    }
    let raw = auth_header.ok_or_else(|| "missing Authorization header".to_owned())?;
    let trimmed = raw.trim();
    if trimmed.len() < 8 || !trimmed[..7].eq_ignore_ascii_case("bearer ") {
        return Err("Authorization is not a Bearer token".to_owned());
    }
    let token = trimmed[7..].trim();
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err("token is not a JWT".to_owned());
    }
    let header: Value = serde_json::from_slice(
        &b64url(parts[0]).ok_or_else(|| "token header is not base64".to_owned())?,
    )
    .map_err(|_| "token header is not JSON".to_owned())?;
    if header.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err("token algorithm is not RS256".to_owned());
    }
    let kid = header
        .get("kid")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "token header has no kid".to_owned())?;
    let payload: Value = serde_json::from_slice(
        &b64url(parts[1]).ok_or_else(|| "token payload is not base64".to_owned())?,
    )
    .map_err(|_| "token payload is not JSON".to_owned())?;
    check_claims(&payload, audience, activity, app.now().unix())?;
    let signature = b64url(parts[2]).ok_or_else(|| "token signature is not base64".to_owned())?;
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let mut keys = cached(app, false).await?;
    let mut key = find_key(&keys.keys, kid).cloned();
    if key.is_none() {
        // The provider may have added a key since the last fetch.
        keys = cached(app, true).await?;
        key = find_key(&keys.keys, kid).cloned();
    }
    let Some(key) = key else {
        return Err(format!("no signing key for kid {kid}"));
    };
    key.pkcs1v15_verify::<rsa::sha2::Sha256>(signing_input.as_bytes(), &signature)
        .map_err(|_| "token signature is not valid".to_owned())?;
    Ok(())
}
