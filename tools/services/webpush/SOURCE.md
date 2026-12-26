# Web Push (RFC 8030), Message Encryption (RFC 8291), aes128gcm (RFC 8188), VAPID (RFC 8292)

- Read: 2026-12-26.
- Docs (from https://www.rfc-editor.org/rfc/):
  - `https://www.rfc-editor.org/rfc/rfc8030.txt` — HTTP Web Push, December 2016.
  - `https://www.rfc-editor.org/rfc/rfc8291.txt` — Message Encryption for Web Push, November 2017.
  - `https://www.rfc-editor.org/rfc/rfc8188.txt` — Encrypted Content-Encoding for HTTP, June 2017.
  - `https://www.rfc-editor.org/rfc/rfc8292.txt` — VAPID for Web Push, November 2017.
- API version: the RFCs are the protocol; no dated API version. No accounts. The push endpoint
  comes from the browser's `PushManager.subscribe()` (`endpoint` URL and `keys.p256dh`,
  `keys.auth` in the subscription JSON, as stored in `push_subscriptions`).

## What we use

1. Requesting delivery (RFC 8030 §5): `POST <endpoint>` with headers:
   - `TTL: <seconds>` (required; RFC 8030 §5.2 — a request without TTL gets 400),
   - `Content-Encoding: aes128gcm` (single value, RFC 8291 §4),
   - `Content-Type: application/octet-stream`,
   - `Authorization: vapid t=<JWT>, k=<public key>` (RFC 8292 §3).
   The reply is 201 Created (accepted for delivery) on success.
2. VAPID (RFC 8292 §2): a P-256 ECDSA key pair made once and kept (our key file seals the
   private key in the settings). The JWT header is `{"typ":"JWT","alg":"ES256"}`, the claims are
   `aud` (the origin of the push endpoint, e.g. `https://push.example.net`), `exp` (at most 24
   hours after the request; we use +12 hours) and `sub` (`mailto:...` when a contact is set).
   The `k` parameter is the uncompressed X9.62 P-256 public key (65 bytes, first octet 0x04),
   base64url with no padding. A separate key pair is used for each message's ECDH (RFC 8292 §3.2).
3. Message encryption (RFC 8291 §3, RFC 8188): one record of aes128gcm:
   - body header: `salt (16) || rs (4, big-endian, 4096) || idlen (1, 65) || keyid (65, ephemeral public key)`,
   - ECDH P-256 shared secret between our fresh ephemeral key and the subscription key `p256dh`;
   - `PRK_key = HMAC-SHA-256(auth_secret, ecdh_secret)`;
   - `key_info = "WebPush: info" || 0x00 || ua_public || as_public`;
   - `IKM = HMAC-SHA-256(PRK_key, key_info || 0x01)`;
   - `PRK = HMAC-SHA-256(salt, IKM)`;
   - `CEK = HMAC-SHA-256(PRK, "Content-Encoding: aes128gcm" || 0x00 || 0x01)[0..16]`;
   - `NONCE = HMAC-SHA-256(PRK, "Content-Encoding: nonce" || 0x00 || 0x01)[0..12]`;
   - plaintext is the JSON text (`Content-Encoding: aes128gcm`), delimiter octet 0x02, no extra padding;
   - ciphertext is AES-128-GCM with an empty additional data.

## Limits and error replies (from the RFCs)

- The body should stay small: a push service is not required to support more than 4096 octets
  (RFC 8291 §4, RFC 8030 §7.2). `rs` must be larger than the plaintext, delimiter, padding and
  16-octet tag; we use 4096.
- 201 Created: accepted, with a `Location` header (RFC 8030 §5). We count it as sent.
- 400 Bad Request: missing TTL, bad field values (RFC 8030 §5.2, §5.3, §5.4), or the push
  service rejects identical VAPID/ECDH keys (RFC 8292 §3.2).
- 404 Not Found (RFC 8030 §7.3) and 410 Gone (RFC 8030 §6.2): the subscription is gone; we
  delete that row.
- 413 Payload Too Large (RFC 8030 §7.2): message too big; we keep the row and report a failure.
- 429 Too Many Requests with `Retry-After` (RFC 8030 §8.4): rate limited; we keep the row.
- 5xx: a fault of the push service; we keep the row.
- 403 Forbidden: VAPID token refused (RFC 8292 §2); we keep the row.
- TLS is required for push endpoints (RFC 8030 §8); our HTTP helper only accepts http/https and
  refuses private addresses unless the office allows them or a test stand-in is set.

## Where the docs leave a doubt

- RFC 8291 §3.4 pseudocode writes `CEK = ...[0..15]` while §3.3 says `L_key = 16` octets and
  RFC 8188 §2.2 says the first 16 octets. We take 16 octets (the test vector in RFC 8291 §5
  decrypts to the documented text with 16).
- The browser decides the endpoint; the old program used pywebpush and generated VAPID keys from
  the environment (`VAPID_PUBLIC_KEY`, `VAPID_PRIVATE_KEY`, `VAPID_CONTACT_EMAIL`). The new
  program makes one P-256 key pair at first use and seals the private key beside the data.
- RFC 8292 allows any `sub` contact URI; the old program used `mailto:` of the sender or
  `noreply@example.invalid`. We keep that. A push service may reject an invalid `sub`; the
  administrator can set the contact address in the settings (`vapid_contact_email`).
