# Made-up examples in the documented shape

## 1. VAPID JWT (RFC 8292 §2.4)

Header:

```json
{"typ":"JWT","alg":"ES256"}
```

Claims:

```json
{"aud":"https://push.example.net","exp":1798286400,"sub":"mailto:office@example.test"}
```

The signature is ES256: SHA-256 of `base64url(header) + "." + base64url(claims)`, signed with
the P-256 key, as 64 raw bytes `r || s` (each 32 bytes), base64url without padding.

## 2. Request for delivery (RFC 8030 §5, RFC 8291 §5, RFC 8292 §2.4)

```http
POST /push/EXAMPLE-ENDPOINT-ID HTTP/1.1
Host: push.example.net
TTL: 60
Content-Encoding: aes128gcm
Content-Type: application/octet-stream
Authorization: vapid t=EXAMPLE.VAPID.JWT,k=BEXAMPLE_65_BYTE_PUBLIC_KEY_IN_BASE64URL
Content-Length: 190
```

Body (binary, shown as base64url): the aes128gcm header `salt(16) || 0x00001000 || 0x41 ||
ephemeral public key (65 bytes)` followed by the AES-128-GCM ciphertext and 16-byte tag.
The plaintext is `{"kind":"mention","title":"Sam Example mentioned you","message":"Sam Example mentioned you in Harbour lease: Can you check this?","type":"info","action":{"url":"/chat/channels/1","label":"Open Team Chat"}}`
followed by the delimiter octet `0x02`.

## 3. Replies

```http
HTTP/1.1 201 Created
Location: https://push.example.net/message/m-1
```

```http
HTTP/1.1 410 Gone
```

```http
HTTP/1.1 429 Too Many Requests
Retry-After: 120
```

```http
HTTP/1.1 413 Payload Too Large
```

```http
HTTP/1.1 400 Bad Request
```

```http
HTTP/1.1 503 Service Unavailable
```
