//! The browser push job (old `smart_reminder_push` / `send_smart_reminder_push_notifications`):
//! builds the actionable smart notices of a person and sends them with the one push sender of
//! core (`twb_core::push`, RFC 8030, RFC 8291, RFC 8292). Without VAPID keys nothing is sent,
//! as in the old program without its VAPID settings; the settings page makes the keys at first use.

use p256::SecretKey;
use p256::elliptic_curve::Generate;
use serde_json::{Value, json};
use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Error, Instant, Result, User};

const RECORD_SIZE: u32 = 4096;
const JWT_SECONDS: i64 = 12 * 3600;

fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|e| Error::internal(format!("no random bytes: {e}")))?;
    Ok(out)
}

/// The encrypted body of one Web Push message (RFC 8291, `aes128gcm` content coding):
/// header (salt, record size, key id length, ephemeral public key) and ciphertext.
pub fn encrypt_web_push(payload: &[u8], ua_public: &[u8], auth: &[u8]) -> Result<Vec<u8>> {
    let sender = SecretKey::generate();
    let sender_bytes: [u8; 32] = sender.to_bytes().into();
    let salt = random_bytes::<16>()?;
    let body = twb_core::push::encrypt_with(&sender_bytes, ua_public, auth, &salt, payload)?;
    if body.len() < 21 + 65 || body[20] as usize != 65 {
        return Err(Error::internal("web push body is too short"));
    }
    let _ = RECORD_SIZE;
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
    let keys = twb_core::push::Vapid {
        public: public_key_b64.trim().to_owned(),
        private: private_key.to_vec(),
        contact: contact.trim().to_owned(),
    };
    let _ = JWT_SECONDS;
    twb_core::push::vapid_authorization(&keys, endpoint, Instant::from_unix(now_unix))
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
/// their push subscriptions through the sender in core. Safe to run again: a notice the person
/// dismissed is not built again by `build_for_user`.
pub async fn smart_reminder_push(app: App) -> Result<()> {
    let users = candidate_users(&app).await?;
    for user_id in users {
        if app.stopping() {
            break;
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
        for payload in &payloads {
            if app.stopping() {
                break;
            }
            if let Err(error) = twb_core::push::send_to_user(&app, user_id, payload).await {
                tracing::warn!("smart reminder push for user {user_id} failed: {error}");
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
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes128Gcm, KeyInit};
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use hkdf::Hkdf;
    use p256::SecretKey;
    use p256::ecdsa::SigningKey;
    use p256::elliptic_curve::sec1::{FromSec1Point, ToSec1Point};
    use sha2::Sha256;

    fn encode_b64(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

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
        let (t, k) = rest.split_once(", ").unwrap();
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
