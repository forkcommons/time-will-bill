//! The browser push job (old `smart_reminder_push` / `send_smart_reminder_push_notifications`):
//! sends the actionable smart notices of a person to the browser push subscriptions of the person,
//! with the Web Push protocol (RFC 8030, RFC 8291, RFC 8292). Without VAPID keys it does nothing,
//! as the old program did without its VAPID settings.

use aes_gcm::aead::Aead;
use aes_gcm::{Aes128Gcm, KeyInit};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use p256::ecdh::EphemeralSecret;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::Generate;
use p256::elliptic_curve::sec1::ToSec1Point;
use serde_json::{Value, json};
use sha2::Sha256;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Error, Result, User};

const RECORD_SIZE: u32 = 4096;
const TTL_SECONDS: &str = "2419200";
const JWT_SECONDS: i64 = 12 * 3600;

struct Subscription {
    id: i64,
    endpoint: String,
    p256dh: String,
    auth: String,
}

fn decode_b64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    URL_SAFE_NO_PAD
        .decode(text)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(text))
        .or_else(|_| URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')))
        .ok()
}

fn encode_b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|e| Error::internal(format!("no random bytes: {e}")))?;
    Ok(out)
}

/// The encrypted body of one Web Push message (RFC 8291, `aes128gcm` content coding):
/// header (salt, record size, key id length, ephemeral public key) and ciphertext.
pub fn encrypt_web_push(payload: &[u8], ua_public: &[u8], auth: &[u8]) -> Result<Vec<u8>> {
    let bad = |what: &str| Error::internal(format!("web push key: {what}"));
    let remote = p256::PublicKey::from_sec1_bytes(ua_public).map_err(|_| bad("p256dh"))?;
    let ephemeral = EphemeralSecret::generate();
    let as_public = ephemeral.public_key().to_sec1_point(false);
    let as_public_bytes = as_public.as_bytes();
    let shared = ephemeral.diffie_hellman(&remote);
    let shared_bytes = shared.raw_secret_bytes();

    // RFC 8291: IKM = HKDF(salt=auth_secret, ikm=ecdh_secret, info="WebPush: info\0"||ua_pub||as_pub)
    let mut key_info = Vec::with_capacity(6 + 65 + 65);
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(ua_public);
    key_info.extend_from_slice(as_public_bytes);
    let extract = Hkdf::<Sha256>::new(Some(auth), shared_bytes.as_slice());
    let mut ikm = [0u8; 32];
    extract
        .expand(&key_info, &mut ikm)
        .map_err(|_| bad("ikm"))?;

    let salt = random_bytes::<16>()?;
    let prk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let mut cek = [0u8; 16];
    prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| bad("cek"))?;
    let mut nonce = [0u8; 12];
    prk.expand(b"Content-Encoding: nonce\0", &mut nonce)
        .map_err(|_| bad("nonce"))?;

    let mut plaintext = payload.to_vec();
    plaintext.push(0x02);
    let cipher = Aes128Gcm::new_from_slice(&cek).map_err(|_| bad("cipher"))?;
    let nonce_arr = aes_gcm::Nonce::<aes_gcm::aes::cipher::consts::U12>::try_from(&nonce[..])
        .map_err(|_| bad("nonce"))?;
    let ciphertext = cipher
        .encrypt(&nonce_arr, plaintext.as_slice())
        .map_err(|_| Error::internal("web push encrypt failed"))?;

    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + ciphertext.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(as_public_bytes.len() as u8);
    body.extend_from_slice(as_public_bytes);
    body.extend_from_slice(&ciphertext);
    Ok(body)
}

/// The VAPID header value of one push endpoint (RFC 8292).
pub fn vapid_header(
    endpoint: &str,
    private_key: &[u8],
    public_key_b64: &str,
    contact: &str,
    now_unix: i64,
) -> Result<String> {
    let url = twb_core::http::Url::parse(endpoint)
        .map_err(|_| Error::internal("web push endpoint is not a URL"))?;
    let aud = url.origin().ascii_serialization();
    let header = encode_b64(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = json!({
        "aud": aud,
        "exp": now_unix + JWT_SECONDS,
        "sub": format!("mailto:{contact}"),
    });
    let claims = encode_b64(serde_json::to_string(&claims)?.as_bytes());
    let input = format!("{header}.{claims}");
    let key = SigningKey::from_slice(private_key)
        .map_err(|_| Error::internal("vapid private key is not a P-256 key"))?;
    let signature: Signature = key.sign(input.as_bytes());
    let sig_bytes = signature.to_bytes();
    let jwt = format!("{input}.{}", encode_b64(sig_bytes.as_ref()));
    Ok(format!("vapid t={jwt}, k={public_key_b64}"))
}

async fn subscriptions_of(app: &App, user_id: i64) -> Result<Vec<Subscription>> {
    app.read(move |r| {
        let mut q = r.prepare(
            "SELECT id, endpoint, keys FROM push_subscriptions WHERE user_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([user_id], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, endpoint, keys) = row?;
            let parsed: Value = serde_json::from_str(&keys).unwrap_or_else(|_| json!({}));
            let p256dh = parsed
                .get("p256dh")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let auth = parsed
                .get("auth")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if !p256dh.is_empty() && !auth.is_empty() {
                out.push(Subscription {
                    id,
                    endpoint,
                    p256dh,
                    auth,
                });
            }
        }
        Ok(out)
    })
    .await
}

async fn candidate_users(app: &App) -> Result<Vec<i64>> {
    app.read(|r| {
        let mut q = r.prepare(
            "SELECT id FROM users WHERE is_active = 1 AND smart_notifications_enabled = 1
               AND (smart_notify_break_reminder = 1 OR smart_notify_end_of_day = 1
                    OR smart_notify_no_tracking = 1 OR smart_notify_missed_clock_in = 1)
             ORDER BY id",
        )?;
        let rows = q.query_map([], |x| x.get(0))?;
        Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
    })
    .await
}

fn note_payload(note: &twb_frame::notify::Notice) -> Value {
    json!({
        "kind": note.kind,
        "title": note.title,
        "message": note.message,
        "type": note.r#type,
        "action": note.action.as_ref().map(|a| json!({"label": a.label, "url": a.url})),
    })
}

/// The job: every active person with smart reminders on gets the actionable notices on all of
/// their push subscriptions. Safe to run again: a notice the person dismissed is not built again
/// by `build_for_user`.
pub async fn smart_reminder_push(app: App) -> Result<()> {
    let (public_key, private_key, contact) = {
        let app = app.clone();
        app.read(|r| {
            let public: String = r.setting("vapid_public_key").unwrap_or_default();
            let private: String = r.secret_setting("vapid_private_key").unwrap_or_default();
            let contact: String = r.setting("vapid_contact_email").unwrap_or_default();
            let sender: String = r.setting("mail_default_sender").unwrap_or_default();
            let public = public.trim().to_owned();
            let private = private.trim().to_owned();
            let contact = if contact.trim().is_empty() {
                sender.trim().to_owned()
            } else {
                contact.trim().to_owned()
            };
            Ok((public, private, contact))
        })
        .await?
    };
    // The old program skipped the job quietly without its VAPID keys.
    if public_key.is_empty() || private_key.is_empty() {
        return Ok(());
    }
    let Some(private_bytes) = decode_b64(&private_key) else {
        tracing::warn!("smart reminder push: the VAPID private key cannot be read");
        return Ok(());
    };
    let contact = if contact.is_empty() {
        "noreply@example.invalid".to_owned()
    } else {
        contact
    };
    let users = candidate_users(&app).await?;
    for user_id in users {
        if app.stopping() {
            break;
        }
        let subscriptions = subscriptions_of(&app, user_id).await?;
        if subscriptions.is_empty() {
            continue;
        }
        let payloads: Vec<Value> = {
            let app = app.clone();
            app.write(move |tx| {
                let Some(user) = User::load(tx, user_id)? else {
                    return Ok(Vec::new());
                };
                let now = tx.now();
                let built = twb_frame::notify::build_for_user(tx, &user, now)?;
                let notices: Vec<Value> = built
                    .notifications
                    .iter()
                    .filter(|notice| matches!(notice.r#type.as_str(), "warning" | "info"))
                    .map(note_payload)
                    .collect();
                Ok(notices)
            })
            .await?
        };
        if payloads.is_empty() {
            continue;
        }
        let now_unix = app.read(|r| Ok(r.now().unix())).await?;
        for payload in &payloads {
            let bytes = serde_json::to_vec(payload)?;
            for sub in &subscriptions {
                if app.stopping() {
                    break;
                }
                let Some(ua_public) = decode_b64(&sub.p256dh) else {
                    tracing::warn!("push subscription {}: p256dh cannot be read", sub.id);
                    continue;
                };
                let Some(auth) = decode_b64(&sub.auth) else {
                    tracing::warn!("push subscription {}: auth secret cannot be read", sub.id);
                    continue;
                };
                let body = match encrypt_web_push(&bytes, &ua_public, &auth) {
                    Ok(body) => body,
                    Err(error) => {
                        tracing::warn!("push subscription {}: {error}", sub.id);
                        continue;
                    }
                };
                let authorization = match vapid_header(
                    &sub.endpoint,
                    &private_bytes,
                    &public_key,
                    &contact,
                    now_unix,
                ) {
                    Ok(value) => value,
                    Err(error) => {
                        tracing::warn!("smart reminder push: {error}");
                        return Ok(());
                    }
                };
                let request = twb_core::http::Request::post(&sub.endpoint)
                    .header("Authorization", authorization)
                    .header("TTL", TTL_SECONDS)
                    .header("Content-Encoding", "aes128gcm")
                    .header("Urgency", "normal")
                    .body("application/octet-stream", body);
                match app.send(request).await {
                    Ok(reply) if reply.ok() => {
                        let id = sub.id;
                        let _ = app
                            .write(move |tx| {
                                tx.execute(
                                    "UPDATE push_subscriptions SET last_used_at = ?1 WHERE id = ?2",
                                    params![tx.now(), id],
                                )?;
                                Ok(())
                            })
                            .await;
                    }
                    Ok(reply) if reply.status == 404 || reply.status == 410 => {
                        // The browser dropped this subscription (RFC 8030): forget it.
                        let id = sub.id;
                        let _ = app
                            .write(move |tx| {
                                tx.execute("DELETE FROM push_subscriptions WHERE id = ?1", [id])?;
                                Ok(())
                            })
                            .await;
                    }
                    Ok(reply) => {
                        tracing::warn!(
                            "push subscription {}: the push service answered {}",
                            sub.id,
                            reply.status
                        );
                    }
                    Err(error) => {
                        tracing::warn!("push subscription {}: {error}", sub.id);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Finds one subscription; kept for the tests of the job.
#[allow(dead_code)]
pub async fn subscription_count(app: &App, user_id: i64) -> Result<i64> {
    let app = app.clone();
    app.read(move |r| {
        let count: Option<i64> = r
            .query_row(
                "SELECT count(*) FROM push_subscriptions WHERE user_id = ?1",
                [user_id],
                |x| x.get(0),
            )
            .optional()?;
        Ok(count.unwrap_or(0))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use hkdf::Hkdf;
    use p256::SecretKey;
    use p256::elliptic_curve::sec1::FromSec1Point;
    use sha2::Sha256;

    /// Reads a Web Push message back as the browser does (RFC 8291, receiver side).
    #[test]
    fn an_encrypted_push_message_decrypts_to_the_payload() {
        let receiver = SecretKey::generate();
        let ua_public = receiver.public_key().to_sec1_point(false);
        let ua_public_bytes = ua_public.as_bytes();
        let auth = [7u8; 16];
        let payload = br#"{"kind":"break_reminder","title":"Break","message":"Time for a break"}"#;

        let body = encrypt_web_push(payload, ua_public_bytes, &auth).unwrap();
        let salt = &body[..16];
        let record_size = u32::from_be_bytes(body[16..20].try_into().unwrap());
        assert_eq!(record_size, RECORD_SIZE);
        let key_len = body[20] as usize;
        assert_eq!(key_len, 65);
        let as_public_bytes = &body[21..21 + key_len];
        let ciphertext = &body[21 + key_len..];

        let as_public = p256::Sec1Point::from_bytes(as_public_bytes).unwrap();
        let as_public_key = p256::PublicKey::from_sec1_point(&as_public).unwrap();
        let shared =
            p256::ecdh::diffie_hellman(receiver.to_nonzero_scalar(), as_public_key.as_affine());
        let mut info = Vec::new();
        info.extend_from_slice(b"WebPush: info\0");
        info.extend_from_slice(ua_public_bytes);
        info.extend_from_slice(as_public_bytes);
        let extract = Hkdf::<Sha256>::new(Some(&auth), shared.raw_secret_bytes().as_slice());
        let mut ikm = [0u8; 32];
        extract.expand(&info, &mut ikm).unwrap();
        let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
        let mut cek = [0u8; 16];
        prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
            .unwrap();
        let mut nonce = [0u8; 12];
        prk.expand(b"Content-Encoding: nonce\0", &mut nonce)
            .unwrap();
        let cipher = Aes128Gcm::new_from_slice(&cek).unwrap();
        let nonce_arr =
            aes_gcm::Nonce::<aes_gcm::aes::cipher::consts::U12>::try_from(&nonce[..]).unwrap();
        let mut plain = cipher.decrypt(&nonce_arr, ciphertext).unwrap();
        assert_eq!(plain.pop(), Some(0x02));
        assert_eq!(plain, payload);
    }

    #[test]
    fn the_vapid_header_carries_a_signed_jwt_for_the_endpoint() {
        let key = SigningKey::from_slice(&[3u8; 32]).unwrap();
        let private = key.to_bytes();
        let public = p256::SecretKey::from_slice(&private)
            .unwrap()
            .public_key()
            .to_sec1_point(false);
        let public_b64 = encode_b64(public.as_bytes());
        let header = vapid_header(
            "https://push.example.test/send/abc",
            private.as_slice(),
            &public_b64,
            "ops@example.test",
            1_700_000_000,
        )
        .unwrap();
        let (scheme, rest) = header.split_once(' ').unwrap();
        assert_eq!(scheme, "vapid");
        let (t, k) = rest.split_once(',').unwrap();
        assert_eq!(t.trim(), format!("t={}", t.trim().trim_start_matches("t=")));
        assert_eq!(k.trim(), format!("k={public_b64}"));
        let jwt = t.trim().trim_start_matches("t=");
        let mut parts = jwt.split('.');
        let jwt_header = parts.next().unwrap();
        let claims = parts.next().unwrap();
        let signature = parts.next().unwrap();
        assert!(parts.next().is_none());
        let header_json: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(jwt_header).unwrap()).unwrap();
        assert_eq!(header_json["alg"], "ES256");
        let claims_json: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims).unwrap()).unwrap();
        assert_eq!(claims_json["aud"], "https://push.example.test");
        assert_eq!(claims_json["sub"], "mailto:ops@example.test");
        assert_eq!(claims_json["exp"], 1_700_000_000 + JWT_SECONDS);
        assert_eq!(URL_SAFE_NO_PAD.decode(signature).unwrap().len(), 64);
    }
}
