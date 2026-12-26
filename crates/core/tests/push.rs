//! Browser push: the sender in core, against a stand-in push service that checks the RFCs.
//! Docs and examples: tools/services/webpush/.

use std::sync::{Arc, Mutex};

use aes_gcm::Aes128Gcm;
use aes_gcm::aead::{Aead, KeyInit, Nonce};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use p256::SecretKey;
use p256::ecdh::diffie_hellman;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::elliptic_curve::Generate;
use serde_json::{Value, json};
use sha2::Sha256;
use twb_core::http::{Method, Request};
use twb_core::push;
use twb_core::testing::TestApp;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    Gone410,
    NotFound404,
    TooLarge,
    RateLimited,
    Unavailable,
}

struct StateData {
    mode: Mode,
    client_private: [u8; 32],
    auth: [u8; 16],
    calls: Vec<(HeaderMap, Vec<u8>)>,
    last_plain: Option<Vec<u8>>,
    /// Requests that did not follow the RFCs (they get 400).
    refused: usize,
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).unwrap();
    mac.update(data);
    let out = mac.finalize().into_bytes();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

fn unb64(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(text.trim().trim_end_matches('='))
        .ok()
}

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Decrypts an RFC 8291/8188 body with the subscription's private key and auth secret.
fn decrypt(client_private: &[u8; 32], auth: &[u8; 16], body: &[u8]) -> Option<Vec<u8>> {
    if body.len() < 16 + 4 + 1 + 65 + 17 {
        return None;
    }
    let salt: [u8; 16] = body[..16].try_into().ok()?;
    let rs = u32::from_be_bytes(body[16..20].try_into().ok()?);
    if rs != push::RECORD_SIZE {
        return None;
    }
    let idlen = body[20] as usize;
    if idlen != 65 || body.len() < 21 + idlen + 17 {
        return None;
    }
    let ua_public = &body[21..21 + idlen];
    let ciphertext = &body[21 + idlen..];
    let client = SecretKey::from_slice(client_private).ok()?;
    let ephemeral = p256::PublicKey::from_sec1_bytes(ua_public).ok()?;
    let shared = diffie_hellman(client.to_nonzero_scalar(), ephemeral.as_affine());
    let ecdh = shared.raw_secret_bytes();
    let prk_key = hmac_sha256(auth, ecdh.as_slice());
    let client_public = client.public_key().to_sec1_bytes();
    let mut key_info = Vec::new();
    key_info.extend_from_slice(b"WebPush: info");
    key_info.push(0);
    key_info.extend_from_slice(&client_public);
    key_info.extend_from_slice(ua_public);
    key_info.push(1);
    let ikm = hmac_sha256(&prk_key, &key_info);
    let prk = hmac_sha256(&salt, &ikm);
    let cek = hmac_sha256(&prk, b"Content-Encoding: aes128gcm\x00\x01");
    let nonce_bytes = hmac_sha256(&prk, b"Content-Encoding: nonce\x00\x01");
    let cipher = Aes128Gcm::new_from_slice(&cek[..16]).ok()?;
    let mut nonce_arr = [0u8; 12];
    nonce_arr.copy_from_slice(&nonce_bytes[..12]);
    let nonce: Nonce<Aes128Gcm> = nonce_arr.into();
    let mut plain = cipher.decrypt(&nonce, ciphertext).ok()?;
    // The last non-zero octet is the final padding delimiter 0x02 (RFC 8188 §2).
    while plain.last() == Some(&0) {
        plain.pop();
    }
    if plain.pop() != Some(0x02) {
        return None;
    }
    Some(plain)
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

async fn push_endpoint(
    State(state): State<Arc<Mutex<StateData>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // The RFCs: POST, TTL, Content-Encoding: aes128gcm, octet-stream body, VAPID header.
    let ttl_ok = header(&headers, "ttl")
        .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
    let encoding_ok = header(&headers, "content-encoding") == Some("aes128gcm");
    let type_ok = header(&headers, "content-type") == Some("application/octet-stream");
    let auth = header(&headers, "authorization").unwrap_or("");
    if !(ttl_ok && encoding_ok && type_ok && auth.starts_with("vapid ")) {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut t = None;
    let mut k = None;
    for part in auth.trim_start_matches("vapid ").split(',') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix("t=") {
            t = Some(v.to_owned());
        } else if let Some(v) = part.strip_prefix("k=") {
            k = Some(v.to_owned());
        }
    }
    let (Some(t), Some(k)) = (t, k) else {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    };
    // Check the ES256 JWT: signature with k, aud = origin, exp within 24 hours.
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() != 3 {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(k_bytes) = unb64(&k) else {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(verifying) = VerifyingKey::from_sec1_bytes(&k_bytes) else {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(sig_bytes) = unb64(parts[2]) else {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(signature) = Signature::from_slice(&sig_bytes) else {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    };
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    if verifying
        .verify(signing_input.as_bytes(), &signature)
        .is_err()
    {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(claims_bytes) = unb64(parts[1]) else {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    };
    let claims: Value = serde_json::from_slice(&claims_bytes).unwrap_or(Value::Null);
    let aud_ok = claims["aud"] == "https://push.example.test";
    let exp = claims["exp"].as_i64().unwrap_or(0);
    let now = 1_772_618_400i64; // the test clock 2026-03-04T10:00:00Z
    let exp_ok = exp > now && exp <= now + 24 * 3600;
    let plain = {
        let guard = state.lock().unwrap();
        decrypt(&guard.client_private, &guard.auth, &body[..])
    };
    if !(aud_ok && exp_ok) || plain.is_none() {
        state.lock().unwrap().refused += 1;
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut guard = state.lock().unwrap();
    guard.calls.push((headers, body.to_vec()));
    guard.last_plain = plain;
    match guard.mode {
        Mode::Normal => {
            let mut reply = Json(json!({"ok": true})).into_response();
            *reply.status_mut() = StatusCode::CREATED;
            reply.headers_mut().insert(
                "location",
                "https://push.example.test/message/m-1".parse().unwrap(),
            );
            reply
        }
        Mode::Gone410 => StatusCode::GONE.into_response(),
        Mode::NotFound404 => StatusCode::NOT_FOUND.into_response(),
        Mode::TooLarge => StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Mode::RateLimited => {
            let mut reply = StatusCode::TOO_MANY_REQUESTS.into_response();
            reply
                .headers_mut()
                .insert("retry-after", "120".parse().unwrap());
            reply
        }
        Mode::Unavailable => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn router(state: Arc<Mutex<StateData>>) -> Router {
    Router::new()
        .route("/push/{id}", post(push_endpoint))
        .with_state(state)
}

async fn setup(mode: Mode) -> (TestApp, Arc<Mutex<StateData>>, i64, Value) {
    let app = TestApp::new(vec![]).await;
    let user = app.member().await;
    let client = SecretKey::generate();
    let client_private: [u8; 32] = client.to_bytes().into();
    let mut auth = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut auth);
    let state = Arc::new(Mutex::new(StateData {
        mode,
        client_private,
        auth,
        calls: Vec::new(),
        last_plain: None,
        refused: 0,
    }));
    app.stand_in(router(state.clone())).await;
    app.write(twb_core::push::ensure_keys).await;
    let endpoint = "https://push.example.test/push/sub-1".to_owned();
    let keys = json!({
        "p256dh": b64(&client.public_key().to_sec1_bytes()),
        "auth": b64(&auth),
    });
    let uid = user.user_id;
    let endpoint_row = endpoint.clone();
    let keys_text = keys.to_string();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO push_subscriptions (user_id, endpoint, keys, platform, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'web', ?4, ?4)",
            twb_core::rusqlite::params![uid, endpoint_row, keys_text, tx.now()],
        )?;
        Ok(())
    })
    .await;
    (app, state, uid, keys)
}

#[tokio::test]
async fn a_push_message_goes_out_as_aes128gcm_with_vapid_and_is_understood() {
    let (app, state, uid, _keys) = setup(Mode::Normal).await;
    let payload = json!({
        "kind": "mention",
        "title": "You were mentioned",
        "message": "Sam Example mentioned you in Harbour lease",
        "type": "info",
        "action": {"url": "/chat/channels/1", "label": "Open Team Chat"}
    });
    let sent = push::send_to_user(&app.app, uid, &payload).await.unwrap();
    assert_eq!(sent, 1);
    {
        let guard = state.lock().unwrap();
        assert_eq!(guard.refused, 0);
        assert_eq!(guard.calls.len(), 1);
        assert_eq!(
            serde_json::from_slice::<Value>(guard.last_plain.as_ref().unwrap()).unwrap(),
            payload
        );
    }
    // The row stays and remembers the last use.
    let last_used: Option<twb_core::Instant> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT last_used_at FROM push_subscriptions WHERE user_id = ?1",
                [uid],
                |x| x.get(0),
            )
            .unwrap_or(None))
        })
        .await;
    assert!(last_used.is_some());
}

#[tokio::test]
async fn a_gone_subscription_is_deleted_and_a_temporary_failure_keeps_it() {
    for (mode, removed, sent) in [
        (Mode::Gone410, true, 0),
        (Mode::NotFound404, true, 0),
        (Mode::RateLimited, false, 0),
        (Mode::Unavailable, false, 0),
        (Mode::TooLarge, false, 0),
    ] {
        let (app, _state, uid, _keys) = setup(mode).await;
        let sent_now =
            push::send_to_user(&app.app, uid, &json!({"kind": "note", "message": "Hello"}))
                .await
                .unwrap();
        assert_eq!(sent_now, sent);
        let count: i64 = app
            .read(move |r| {
                Ok(r.query_row(
                    "SELECT count(*) FROM push_subscriptions WHERE user_id = ?1",
                    [uid],
                    |x| x.get(0),
                )?)
            })
            .await;
        assert_eq!(count, if removed { 0 } else { 1 });
    }
}

#[tokio::test]
async fn the_push_service_refuses_a_request_that_breaks_the_rfcs() {
    let (app, state, _uid, _keys) = setup(Mode::Normal).await;
    // No TTL header: RFC 8030 §5.2 says the push service answers 400.
    let request = Request::new(Method::POST, "https://push.example.test/push/sub-1")
        .header("content-encoding", "aes128gcm")
        .body("application/octet-stream", vec![1u8, 2, 3]);
    let reply = app.app.send(request).await.unwrap();
    assert_eq!(reply.status, 400);
    // Wrong method (GET): refused too.
    let reply = app
        .app
        .send(Request::get("https://push.example.test/push/sub-1"))
        .await
        .unwrap();
    assert!(
        reply.status == 405 || reply.status == 404,
        "{}",
        reply.status
    );
    assert!(state.lock().unwrap().calls.is_empty());
}

#[tokio::test]
async fn the_vapid_keys_are_made_once_and_the_private_key_is_sealed() {
    let app = TestApp::new(vec![]).await;
    let user = app.member().await;
    let first = user.get("/api/v1/push/config").await;
    assert_eq!(first.status, 200, "{}", first.json);
    let public = first.json["public_key"].as_str().unwrap().to_owned();
    let bytes = unb64(&public).unwrap();
    assert_eq!(bytes.len(), 65);
    assert_eq!(bytes[0], 0x04);
    // A second look gives the same key.
    let second = user.get("/api/v1/push/config").await;
    assert_eq!(second.json["public_key"], public);
    // The stored private key is sealed, not plain base64.
    let stored: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT value FROM core_settings WHERE key = 'vapid_private_key'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(stored.starts_with("sealed:v1:"), "{stored}");
    // A push to a person without subscriptions sends nothing and makes no call.
    assert_eq!(
        push::send_to_user(&app.app, 999, &json!({"title": "x"}))
            .await
            .unwrap(),
        0
    );
}
