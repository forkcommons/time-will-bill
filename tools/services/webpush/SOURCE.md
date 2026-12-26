# Web Push (browser push service)

Read on 2026-12-26. Public documents only; no account, no request to a push service.

## Documents read
- RFC 8030, "Generic Event Delivery Using HTTP Push" (December 2016):
  https://www.rfc-editor.org/rfc/rfc8030.txt
- RFC 8291, "Message Encryption for Web Push" (November 2017):
  https://www.rfc-editor.org/rfc/rfc8291.txt
- RFC 8292, "Voluntary Application Server Identification (VAPID) for Web Push"
  (November 2017): https://www.rfc-editor.org/rfc/rfc8292.txt
- The subscription object (`endpoint`, `keys.p256dh`, `keys.auth`) is what the browser
  Push API gives the page; the program stores it in `push_subscriptions` through the old
  doors of the API area (`/api/push/subscribe`, `/api/push/subscriptions`).

## Protocol version
- HTTP POST to the subscription `endpoint` (subscription URI; its path is chosen by the
  push service, so any path is valid for that endpoint).
- Request headers used: `TTL` (seconds, RFC 8030 section 5.2), `Urgency` (one of
  `very-low`, `low`, `normal`, `high`, RFC 8030 section 5.3), `Content-Encoding: aes128gcm`
  (RFC 8188 / RFC 8291), `Authorization: vapid t=<JWT>, k=<public key>` (RFC 8292).
- Body: one `aes128gcm` record. Header: 16-byte salt, 4-byte big-endian record size `rs`
  (4096), 1-byte key id length (65), 65-byte uncompressed P-256 application server public
  key; then the ciphertext with its 16-byte tag. Plaintext is the JSON payload followed by
  the delimiter byte `0x02`.
- Key schedule (RFC 8291 section 3.3):
  `key_info = "WebPush: info" || 0x00 || ua_public || as_public`,
  `IKM = HKDF(salt=auth_secret, ikm=ecdh_secret, info=key_info, 32)`,
  `CEK = HKDF(salt=salt, ikm=IKM, info="Content-Encoding: aes128gcm" || 0x00, 16)`,
  `NONCE = HKDF(salt=salt, ikm=IKM, info="Content-Encoding: nonce" || 0x00, 12)`.
- VAPID JWT (RFC 8292 section 2): header `{"typ":"JWT","alg":"ES256"}`, claims `aud`
  (origin of the endpoint), `exp` (at most 24 hours after the token was made; this program
  uses 12 hours) and `sub` (`mailto:` contact). ES256 signature over the header and claims,
  base64url without padding.

## What we use from it
- `crates/core/src/push.rs`: the one sender of the program (`send_to_user`, `encrypt_with`,
  `vapid_authorization`, `ensure_keys`). The office's VAPID keys and contact are settings
  declared by core (`vapid_public_key`, `vapid_private_key` sealed, `vapid_contact_email`);
  `GET /api/v1/push/config` makes and seals the key pair at first use for the browser
  subscription on the person's settings page (`/service-worker.js` shows the messages).
- Used by the browser push messages for names in chat and comments (`chat`, `notes`) and by
  the job `smart_reminder_push` of the reminders area (old `send_smart_reminder_push`).
  Without both keys nothing is sent, as the old program without its VAPID settings.
- `crates/areas/reminders/src/push.rs` keeps `encrypt_web_push` and `vapid_header` as small
  wrappers around the core sender for the reminders tests.

## Limits and error replies (RFC 8030)
- A successful delivery is `201 Created`; `202 Accepted` is also a success (delivery to
  the user agent is confirmed later).
- `400 Bad Request`: an invalid header (for example two `Urgency` values or no `TTL`).
- `401 Unauthorized` / `403 Forbidden`: the VAPID JWT is missing or not accepted.
- `404 Not Found`: the push subscription URI is not known.
- `410 Gone`: the subscription is no longer valid; the application server must stop
  using it (this program deletes the stored subscription).
- `413 Payload Too Large`: the message is larger than the push service accepts.
- `429 Too Many Requests`: slow down; the reply may carry `Retry-After`.
- `5xx`: the push service failed; it may carry `Retry-After`.
- This program keeps the subscription on any reply other than 201/202, 404 and 410 and
  tries again at the next run of the job.

## Doubts
- The RFCs do not fix the record size: this program uses 4096 bytes (RFC 8291 allows the
  push service to ignore it). They also do not fix a default TTL; this program sends
  2419200 seconds (28 days), the value of the old push library.
- A device subscription from the phone area uses `fcm://` endpoints, not push service
  URLs; the job skips those (URL parse or send fails and is logged) because the HTTP Web
  Push protocol does not apply to them.
