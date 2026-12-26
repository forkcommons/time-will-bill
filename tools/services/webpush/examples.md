# Web Push: made-up examples in the documented shape

All values are made up and are not real keys, tokens or endpoints.

## A push message to a subscription (RFC 8030 / 8291 / 8292)

Request:
```
POST /send/abc123 HTTP/1.1
Host: push.example.test
TTL: 2419200
Urgency: normal
Content-Encoding: aes128gcm
Authorization: vapid t=eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiJ9.eyJhdWQiOiJodHRwczovL3B1c2guZXhhbXBsZS50ZXN0IiwiZXhwIjoxODAwMDAwMDAwLCJzdWIiOiJtYWlsdG86b3BzQGV4YW1wbGUudGVzdCJ9.AAAA, k=BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs
Content-Type: application/octet-stream

<16-byte salt><record size 00 00 10 00><key length 41><65-byte server public key><ciphertext and 16-byte tag>
```

Plaintext before encryption (the JSON the browser receives after decryption):
```json
{"kind":"end_of_day_reminder","title":"End of day","message":"It's nearly end of day. You've logged 6.5h today.","type":"info","action":{"label":"View today's entries","url":"/time-entries"}}
```

Replies:
```
HTTP/1.1 201 Created
Date: Thu, 11 Dec 2025 23:56:55 GMT
```
```
HTTP/1.1 202 Accepted
Date: Thu, 11 Dec 2025 23:56:55 GMT
```
```
HTTP/1.1 404 Not Found
```
```
HTTP/1.1 410 Gone
```
```
HTTP/1.1 429 Too Many Requests
Retry-After: 120
```
```
HTTP/1.1 503 Service Unavailable
Retry-After: 30
```

## Refused requests

The program's stand-in test server refuses (RFC 8030 / 8292):
- another method than `POST`: `405 Method Not Allowed`;
- no `Authorization: vapid t=..., k=...` header: `401 Unauthorized`;
- no `TTL` or a TTL that is not a whole number: `400 Bad Request`;
- a `Content-Encoding` other than `aes128gcm`: `415 Unsupported Media Type`;
- an `Urgency` other than `very-low`, `low`, `normal`, `high`: `400 Bad Request`;
- a body without the 21-byte header, without a 65-byte public key or without a record
  size: `400 Bad Request`.
