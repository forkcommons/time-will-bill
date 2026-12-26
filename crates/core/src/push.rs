//! Browser push messages: RFC 8030 delivery, RFC 8291/8188 aes128gcm encryption and RFC 8292 VAPID.
//! The documents and the examples are in `tools/services/webpush/`. One sender for every area.

use aes_gcm::Aes128Gcm;
use aes_gcm::aead::{Aead, KeyInit, Nonce};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use p256::SecretKey;
use p256::ecdh::diffie_hellman;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::Generate;
use rand::RngCore;
use rusqlite::OptionalExtension;
use serde_json::Value;
use sha2::Sha256;

use crate::Instant;
use crate::app::App;
use crate::db::Tx;
use crate::error::{Error, Result};
use crate::http::{Method, Request};

pub const PUBLIC_KEY_SETTING: &str = "vapid_public_key";
pub const PRIVATE_KEY_SETTING: &str = "vapid_private_key";
pub const CONTACT_SETTING: &str = "vapid_contact_email";
/// How long a push message may wait at the push service (RFC 8030 §5.2).
pub const TTL_SECONDS: u32 = 2_419_200;
/// Record size of the single aes128gcm record (RFC 8291 §4).
pub const RECORD_SIZE: u32 = 4096;
/// RFC 8030 §7.2: a push service is not required to accept more than 4096 octets.
const MAX_BODY: usize = 4096;
/// VAPID tokens last at most 24 hours (RFC 8292 §2); we use 12.
const VAPID_LIFETIME_SECONDS: i64 = 12 * 3600;

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn unb64(text: &str) -> Result<Vec<u8>> {
    let cleaned = text.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(cleaned)
        .map_err(|_| Error::internal("the push key is not base64url"))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(data);
    let out = mac.finalize().into_bytes();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

/// The VAPID key pair and contact address, made and sealed at first use.
#[derive(Clone)]
pub struct Vapid {
    /// Uncompressed P-256 public key, base64url (RFC 8292 §3.2).
    pub public: String,
    /// The 32-byte private scalar.
    pub private: Vec<u8>,
    pub contact: String,
}

/// Reads the VAPID key pair that was made at first use, or `None` when there is none yet.
pub fn load_keys(r: &crate::db::Reader) -> Result<Option<Vapid>> {
    let public: String = r.setting::<String>(PUBLIC_KEY_SETTING).unwrap_or_default();
    let private_text: String = r.secret_setting(PRIVATE_KEY_SETTING).unwrap_or_default();
    let contact: String = r.setting::<String>(CONTACT_SETTING).unwrap_or_default();
    if public.trim().is_empty() || private_text.trim().is_empty() {
        return Ok(None);
    }
    let private = unb64(&private_text)?;
    if private.len() != 32 {
        return Ok(None);
    }
    Ok(Some(Vapid {
        public: public.trim().to_owned(),
        private,
        contact,
    }))
}

/// Reads the VAPID key pair; makes one and seals it when there is none yet (first use).
pub fn ensure_keys(tx: &Tx) -> Result<Vapid> {
    if let Some(keys) = load_keys(tx)? {
        return Ok(keys);
    }
    let secret = SecretKey::generate();
    let private = secret.to_bytes().to_vec();
    let public = b64(&secret.public_key().to_sec1_bytes());
    let contact: String = tx.setting::<String>(CONTACT_SETTING).unwrap_or_default();
    tx.set_setting(PUBLIC_KEY_SETTING, &public)?;
    tx.set_setting(PRIVATE_KEY_SETTING, &b64(&private))?;
    Ok(Vapid {
        public,
        private,
        contact,
    })
}

/// Encrypts one push message with the sender's ephemeral key (RFC 8291 §3, RFC 8188 §2).
/// `sender_private` is the 32-byte ECDH private scalar; `ua_public` is the subscription's
/// 65-byte P-256 point; `auth_secret` is the 16-byte subscription auth secret.
pub fn encrypt_with(
    sender_private: &[u8; 32],
    ua_public_bytes: &[u8],
    auth_secret: &[u8],
    salt: &[u8; 16],
    payload: &[u8],
) -> Result<Vec<u8>> {
    let internal = || Error::internal("push encryption failed");
    let sender = SecretKey::from_slice(sender_private).map_err(|_| internal())?;
    let ua_public = p256::PublicKey::from_sec1_bytes(ua_public_bytes).map_err(|_| internal())?;
    let as_public = sender.public_key().to_sec1_bytes();
    if as_public.len() != 65 || ua_public_bytes.len() != 65 {
        return Err(internal());
    }
    let shared = diffie_hellman(sender.to_nonzero_scalar(), ua_public.as_affine());
    let ecdh_secret = shared.raw_secret_bytes();
    // RFC 8291 §3.3 and §3.4.
    let prk_key = hmac_sha256(auth_secret, ecdh_secret.as_slice());
    let mut key_info = Vec::with_capacity(13 + 1 + 65 + 65 + 1);
    key_info.extend_from_slice(b"WebPush: info");
    key_info.push(0);
    key_info.extend_from_slice(ua_public_bytes);
    key_info.extend_from_slice(&as_public);
    key_info.push(1);
    let ikm = hmac_sha256(&prk_key, &key_info);
    let prk = hmac_sha256(salt, &ikm);
    let cek = hmac_sha256(&prk, b"Content-Encoding: aes128gcm\x00\x01");
    let nonce_bytes = hmac_sha256(&prk, b"Content-Encoding: nonce\x00\x01");
    let cipher = Aes128Gcm::new_from_slice(&cek[..16]).map_err(|_| internal())?;
    let mut nonce_arr = [0u8; 12];
    nonce_arr.copy_from_slice(&nonce_bytes[..12]);
    let nonce: Nonce<Aes128Gcm> = nonce_arr.into();
    // One record: the JSON payload, the final padding delimiter 0x02 and no extra padding.
    let mut plaintext = Vec::with_capacity(payload.len() + 1);
    plaintext.extend_from_slice(payload);
    plaintext.push(0x02);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_slice())
        .map_err(|_| internal())?;
    let mut out = Vec::with_capacity(16 + 4 + 1 + 65 + ciphertext.len());
    out.extend_from_slice(salt);
    out.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    out.push(65);
    out.extend_from_slice(&as_public);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// The `Authorization: vapid t=..., k=...` header value (RFC 8292 §3).
pub fn vapid_authorization(keys: &Vapid, endpoint: &str, now: Instant) -> Result<String> {
    let url =
        url::Url::parse(endpoint).map_err(|_| Error::internal("push endpoint is not a URL"))?;
    let mut origin = format!(
        "{}://{}",
        url.scheme(),
        url.host_str()
            .ok_or_else(|| Error::internal("push endpoint has no host"))?
    );
    if let Some(port) = url.port() {
        origin.push_str(&format!(":{port}"));
    }
    let header = serde_json::json!({"typ": "JWT", "alg": "ES256"});
    let mut claims = serde_json::json!({
        "aud": origin,
        "exp": now.unix() + VAPID_LIFETIME_SECONDS,
    });
    let contact = keys.contact.trim();
    if !contact.is_empty() {
        let sub = if contact.contains(':') {
            contact.to_owned()
        } else {
            format!("mailto:{contact}")
        };
        claims["sub"] = Value::String(sub);
    }
    let signing_input = format!(
        "{}.{}",
        b64(serde_json::to_string(&header)?.as_bytes()),
        b64(serde_json::to_string(&claims)?.as_bytes())
    );
    let signing = SigningKey::from_slice(&keys.private)
        .map_err(|_| Error::internal("the VAPID private key is not valid"))?;
    let signature: Signature = signing.sign(signing_input.as_bytes());
    let jwt = format!("{signing_input}.{}", b64(&signature.to_bytes()));
    Ok(format!("vapid t={jwt}, k={}", keys.public))
}

struct Subscription {
    id: i64,
    endpoint: String,
    p256dh: String,
    auth: String,
}

async fn subscriptions(app: &App, user_id: i64) -> Result<Vec<Subscription>> {
    let rows: Vec<(i64, String, String)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, endpoint, keys FROM push_subscriptions WHERE user_id = ?1 ORDER BY id",
            )?;
            let mapped =
                q.query_map([user_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            Ok(mapped.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    let mut out = Vec::new();
    for (id, endpoint, keys_text) in rows {
        // Mobile device tokens (fcm://) are not web push.
        if !endpoint.starts_with("https://") {
            continue;
        }
        let keys: Value = serde_json::from_str(&keys_text).unwrap_or(Value::Null);
        let p256dh = keys
            .get("p256dh")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let auth = keys
            .get("auth")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        out.push(Subscription {
            id,
            endpoint,
            p256dh,
            auth,
        });
    }
    Ok(out)
}

fn payload_bytes(payload: &Value) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(payload)?;
    // RFC 8291 §4: the body has the 86-octet header, one delimiter and 16 tag octets.
    if bytes.len() + 86 + 1 + 16 > MAX_BODY {
        return Err(Error::invalid("The push message is too large."));
    }
    Ok(bytes)
}

/// Sends one message to every browser subscription of a person. Returns how many were accepted.
/// Subscriptions that the push service says are gone (404/410) are removed.
pub async fn send_to_user(app: &App, user_id: i64, payload: &Value) -> Result<usize> {
    let subs = subscriptions(app, user_id).await?;
    if subs.is_empty() {
        return Ok(0);
    }
    let body_text = payload_bytes(payload)?;
    let now = app.read(|r| Ok(r.now())).await?;
    // Without the office's VAPID keys nothing is sent (the settings page makes them at first use).
    let Some(keys) = app.read(load_keys).await? else {
        return Ok(0);
    };
    let mut sent = 0usize;
    for sub in subs {
        let ua_public = match unb64(&sub.p256dh) {
            Ok(bytes) if bytes.len() == 65 && bytes[0] == 0x04 => bytes,
            _ => {
                tracing::warn!("push subscription {} has no valid p256dh key", sub.id);
                continue;
            }
        };
        let auth = match unb64(&sub.auth) {
            Ok(bytes) if bytes.len() == 16 => bytes,
            _ => {
                tracing::warn!("push subscription {} has no valid auth secret", sub.id);
                continue;
            }
        };
        let sender = SecretKey::generate();
        let sender_bytes: [u8; 32] = sender.to_bytes().into();
        let mut salt = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut salt);
        let body = encrypt_with(&sender_bytes, &ua_public, &auth, &salt, &body_text)?;
        let auth_header = vapid_authorization(&keys, &sub.endpoint, now)?;
        let request = Request::new(Method::POST, sub.endpoint.clone())
            .header("ttl", TTL_SECONDS.to_string())
            .header("content-encoding", "aes128gcm")
            .header("authorization", auth_header)
            .body("application/octet-stream", body);
        match crate::http::send(app, request).await {
            Ok(reply) if (200..300).contains(&reply.status) => {
                sent += 1;
                let id = sub.id;
                app.write(move |tx| {
                    tx.execute(
                        "UPDATE push_subscriptions SET last_used_at = ?1, updated_at = ?1 WHERE id = ?2",
                        (tx.now(), id),
                    )?;
                    Ok(())
                })
                .await?;
            }
            Ok(reply) if reply.status == 404 || reply.status == 410 => {
                // RFC 8030 §7.3 and §6.2: the subscription is expired.
                let id = sub.id;
                let endpoint = sub.endpoint.clone();
                app.write(move |tx| {
                    tx.execute("DELETE FROM push_subscriptions WHERE id = ?1", [id])?;
                    tx.log(crate::db::Change::deleted(
                        "push_subscription",
                        id,
                        &endpoint,
                    ))?;
                    Ok(())
                })
                .await?;
            }
            Ok(reply) => {
                tracing::warn!(
                    "push service answered {} for subscription {}",
                    reply.status,
                    sub.id
                );
            }
            Err(error) => {
                tracing::warn!("push message to subscription {} failed: {}", sub.id, error);
            }
        }
    }
    Ok(sent)
}

/// True when the person has at least one browser subscription.
pub fn has_subscriptions(r: &crate::db::Reader, user_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM push_subscriptions WHERE user_id = ?1 AND endpoint LIKE 'https://%')",
        [user_id],
        |x| x.get(0),
    )
    .optional()?
    .unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rfc_8291_example_encrypts_to_the_documented_body() {
        // RFC 8291 §5: "When I grow up, I want to be a watermelon".
        let receiver_private = unb64("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94").unwrap();
        let receiver = SecretKey::from_slice(&receiver_private).unwrap();
        let ua_public = receiver.public_key().to_sec1_bytes();
        let sender_private: [u8; 32] = unb64("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")
            .unwrap()
            .try_into()
            .unwrap();
        let auth = unb64("BTBZMqHH6r4Tts7J_aSIgg").unwrap();
        let salt: [u8; 16] = unb64("DGv6ra1nlYgDCS1FRnbzlw").unwrap().try_into().unwrap();
        let payload = b"When I grow up, I want to be a watermelon";
        let body = encrypt_with(&sender_private, &ua_public, &auth, &salt, payload).unwrap();
        let expected = URL_SAFE_NO_PAD
            .decode(concat!(
                "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml",
                "mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT",
                "pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
            ))
            .unwrap();
        assert_eq!(body, expected);
    }
}
